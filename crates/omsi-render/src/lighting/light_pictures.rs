/// Corona and cookie pictures decoded away from the frame.
#[derive(Default)]
pub struct LightPictures {
    pub coronas: Vec<(u16, omsi_texture::Image)>,
    /// None: the file cannot be read.
    pub cookies: Vec<(u16, Option<omsi_texture::Image>)>,
}

/// What a worker reads for [`LightPictures`]: `taken` is `Renderer::pictures_taken` once
/// they are handed over.
pub struct LightPicturesComing {
    pub taken: (usize, usize),
    pub read: std::sync::Arc<std::sync::OnceLock<LightPictures>>,
}

/// Whether corona picture `id` (numbered from 1 as listed) is still to come, `taken` of them
/// having been handed over.
pub(crate) fn corona_waits(id: u16, taken: usize) -> bool {
    usize::from(id) > taken
}

#[cfg(test)]
mod light_picture_tests {
    #[test]
    fn a_picture_listed_while_others_are_read_waits_for_its_own_turn() {
        let handed_over = 1;
        assert!(!super::corona_waits(0, 0), "the standard glow never waits");
        assert!(!super::corona_waits(1, handed_over));
        assert!(super::corona_waits(2, handed_over));
    }
}
