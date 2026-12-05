//! A depot's content: its manifest (the files and the chunks they are made of) and the chunks
//! themselves, each AES-256 encrypted with the depot's key and compressed.

use crate::proto::Msg;
use aes::cipher::{BlockCipherDecrypt, BlockModeDecrypt, KeyInit, KeyIvInit, block_padding::Pkcs7};
use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use std::io::{Cursor, Read};

/// Steam's symmetric decryption: the first 16 bytes are the IV, encrypted with AES-256-ECB;
/// the rest is AES-256-CBC with PKCS#7 padding.
pub fn symmetric_decrypt(key: &[u8; 32], data: &[u8]) -> Result<Vec<u8>> {
    if data.len() < 32 || data.len() % 16 != 0 {
        bail!("encrypted data of {} bytes is not whole blocks", data.len());
    }
    let ecb = aes::Aes256::new(key.into());
    let mut iv = aes::Block::try_from(&data[..16]).unwrap();
    ecb.decrypt_block(&mut iv);
    let cbc = cbc::Decryptor::<aes::Aes256>::new(key.into(), &iv);
    cbc.decrypt_padded_vec::<Pkcs7>(&data[16..])
        .map_err(|_| anyhow!("wrong depot key (bad padding)"))
}

/// Steam's chunk checksum: Adler-32 started from 0 instead of 1.
pub fn adler(data: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let (mut a, mut b) = (0u32, 0u32);
    // 5552 bytes is the most that can be summed before the 32-bit sums could overflow
    for block in data.chunks(5552) {
        for &c in block {
            a += c as u32;
            b += a;
        }
        a %= MOD;
        b %= MOD;
    }
    a | (b << 16)
}

/// Turns a downloaded chunk into its bytes: decrypt, decompress, check.
pub fn unpack_chunk(key: &[u8; 32], data: &[u8], chunk: &Chunk) -> Result<Vec<u8>> {
    let plain = symmetric_decrypt(key, data)?;
    let out = decompress(&plain, chunk.original as usize)?;
    if out.len() != chunk.original as usize {
        bail!(
            "chunk is {} bytes, the manifest says {}",
            out.len(),
            chunk.original
        );
    }
    if adler(&out) != chunk.crc {
        bail!("chunk checksum does not match");
    }
    Ok(out)
}

fn decompress(d: &[u8], size: usize) -> Result<Vec<u8>> {
    if d.starts_with(b"VSZa") {
        // VZstd: "VSZa", a CRC, a zstd frame, then a 15-byte footer ending "zsv"
        if d.len() < 8 + 15 {
            bail!("VZstd chunk too short");
        }
        return zstd::bulk::decompress(&d[8..d.len() - 15], size).context("zstd chunk");
    }
    if d.starts_with(b"VZa") {
        // VZip: "VZa", a CRC or a time, 5 bytes of LZMA properties, the LZMA stream, then
        // the CRC, the size and "zv". lzma-rs reads the classic .lzma header (properties
        // and the unpacked size), so one is put together.
        if d.len() < 12 + 10 || !d.ends_with(b"zv") {
            bail!("VZip chunk is malformed");
        }
        let mut alone = Vec::with_capacity(d.len());
        alone.extend_from_slice(&d[7..12]);
        alone.extend_from_slice(&(size as u64).to_le_bytes());
        alone.extend_from_slice(&d[12..d.len() - 10]);
        let mut out = Vec::with_capacity(size);
        lzma_rs::lzma_decompress(&mut Cursor::new(alone), &mut out)
            .map_err(|e| anyhow!("LZMA chunk: {e}"))?;
        return Ok(out);
    }
    if d.starts_with(b"PK\x03\x04") {
        let mut z = zip::ZipArchive::new(Cursor::new(d))?;
        let mut out = Vec::with_capacity(size);
        z.by_index(0)?.read_to_end(&mut out)?;
        return Ok(out);
    }
    bail!(
        "chunk has an unknown compression ({:02x?})",
        &d[..d.len().min(4)]
    )
}

/// One chunk of a file.
#[derive(Debug, Clone)]
pub struct Chunk {
    /// Its SHA-1, which names it on the CDN.
    pub sha: Vec<u8>,
    pub crc: u32,
    pub offset: u64,
    pub original: u32,
    pub compressed: u32,
}

impl Chunk {
    pub fn id(&self) -> String {
        self.sha.iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// `EDepotFileFlag::Directory`.
pub const FLAG_DIRECTORY: u32 = 64;
/// `EDepotFileFlag::Symlink`.
pub const FLAG_SYMLINK: u32 = 512;

#[derive(Debug, Clone)]
pub struct FileEntry {
    /// The path inside the depot, with `/` between folders.
    pub name: String,
    pub size: u64,
    pub flags: u32,
    pub sha: Vec<u8>,
    pub chunks: Vec<Chunk>,
}

#[derive(Debug, Clone)]
pub struct Manifest {
    pub depot_id: u32,
    pub id: u64,
    pub files: Vec<FileEntry>,
    /// The size of all its files.
    pub size: u64,
}

const PAYLOAD_MAGIC: u32 = 0x71F6_17D0;
const METADATA_MAGIC: u32 = 0x1F48_12BE;
const SIGNATURE_MAGIC: u32 = 0x1B81_B817;
const END_MAGIC: u32 = 0x32C4_15AB;

impl Manifest {
    /// Reads a manifest as the CDN serves it (a zip of one file), decrypting its file
    /// names with the depot's key when they are encrypted.
    pub fn parse(zipped: &[u8], key: &[u8; 32]) -> Result<Self> {
        let mut raw = Vec::new();
        if zipped.starts_with(b"PK\x03\x04") {
            zip::ZipArchive::new(Cursor::new(zipped))?
                .by_index(0)?
                .read_to_end(&mut raw)?;
        } else {
            raw = zipped.to_vec();
        }
        let (mut payload, mut meta) = (None, None);
        let mut pos = 0;
        while pos + 8 <= raw.len() {
            let magic = u32::from_le_bytes(raw[pos..pos + 4].try_into().unwrap());
            if magic == END_MAGIC {
                break;
            }
            let n = u32::from_le_bytes(raw[pos + 4..pos + 8].try_into().unwrap()) as usize;
            let body = raw
                .get(pos + 8..pos + 8 + n)
                .ok_or_else(|| anyhow!("manifest cut short"))?;
            pos += 8 + n;
            match magic {
                PAYLOAD_MAGIC => payload = Some(body),
                METADATA_MAGIC => meta = Some(body),
                SIGNATURE_MAGIC => {}
                m => bail!("manifest section {m:#x} is not known (an old manifest format?)"),
            }
        }
        let meta = Msg::parse(meta.ok_or_else(|| anyhow!("manifest has no metadata"))?)?;
        let payload = Msg::parse(payload.ok_or_else(|| anyhow!("manifest has no file list"))?)?;
        // (ContentManifestMetadata: 1 depot_id, 2 gid_manifest, 4 filenames_encrypted)
        let encrypted = meta.bool(4);
        let mut files = Vec::new();
        // (ContentManifestPayload: 1 mappings { 1 filename, 2 size, 3 flags, 5 sha_content,
        // 6 chunks { 1 sha, 2 crc, 3 offset, 4 cb_original, 5 cb_compressed } })
        for f in payload.msgs(1)? {
            let mut name = f.str(1);
            if encrypted {
                // (the base64 is broken into lines)
                let b64: String = name.chars().filter(|c| !c.is_ascii_whitespace()).collect();
                let raw = base64::engine::general_purpose::STANDARD.decode(b64)?;
                let plain = symmetric_decrypt(key, &raw).context("decrypting a file name")?;
                name = String::from_utf8_lossy(&plain)
                    .trim_end_matches('\0')
                    .to_owned();
            }
            let mut chunks: Vec<Chunk> = f
                .msgs(6)?
                .iter()
                .map(|c| Chunk {
                    sha: c.bytes(1).to_vec(),
                    crc: c.u32(2),
                    offset: c.u64(3),
                    original: c.u32(4),
                    compressed: c.u32(5),
                })
                .collect();
            chunks.sort_by_key(|c| c.offset);
            files.push(FileEntry {
                name: name.replace('\\', "/"),
                size: f.u64(2),
                flags: f.u32(3),
                sha: f.bytes(5).to_vec(),
                chunks,
            });
        }
        files.sort_by(|a, b| a.name.cmp(&b.name));
        let size = files.iter().map(|f| f.size).sum();
        Ok(Self {
            depot_id: meta.u32(1),
            id: meta.u64(2),
            files,
            size,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aes::cipher::{BlockCipherEncrypt, BlockModeEncrypt};

    fn encrypt(key: &[u8; 32], iv: [u8; 16], plain: &[u8]) -> Vec<u8> {
        let mut head = aes::Block::from(iv);
        aes::Aes256::new(key.into()).encrypt_block(&mut head);
        let mut out = head.to_vec();
        out.extend(
            cbc::Encryptor::<aes::Aes256>::new(key.into(), &iv.into())
                .encrypt_padded_vec::<Pkcs7>(plain),
        );
        out
    }

    #[test]
    fn decrypts_steam_style() {
        let key = [7u8; 32];
        let msg = b"Vehicles\\MAN_SD202\\SD202.bus\0";
        let enc = encrypt(&key, [3u8; 16], msg);
        assert_eq!(symmetric_decrypt(&key, &enc).unwrap(), msg);
        assert!(
            symmetric_decrypt(&[8u8; 32], &enc).is_err()
                || symmetric_decrypt(&[8u8; 32], &enc).unwrap() != msg
        );
    }

    #[test]
    fn adler_from_zero() {
        // Adler-32 of "Wikipedia" is 0x11E60398 from 1; from 0 the low half loses the 1 and
        // the high half loses one per byte (9)
        assert_eq!(adler(b"Wikipedia"), 0x11E6_0398 - 1 - (9 << 16));
        assert_eq!(adler(&[]), 0);
    }

    #[test]
    fn zstd_chunk() {
        let data = b"OMSI 2 ".repeat(1000);
        let mut d = b"VSZa\0\0\0\0".to_vec();
        d.extend(zstd::bulk::compress(&data, 3).unwrap());
        d.extend_from_slice(&[0u8; 12]);
        d.extend_from_slice(b"zsv");
        assert_eq!(decompress(&d, data.len()).unwrap(), data);
    }
}
