//! The models of what people carry that are in the game itself (`assets/props`, made for
//! openOMSI; `CREDITS.txt` there): nothing to download or to install, and the same for
//! everybody in a multiplayer game.

macro_rules! models {
    ($($name:literal)*) => {
        /// The file names and the files.
        pub const MODELS: &[(&str, &[u8])] = &[$((
            concat!($name, ".glb"),
            include_bytes!(concat!("../../../../../../assets/props/", $name, ".glb")),
        )),*];
    };
}

/// Their `props.json`.
pub const COLOURS: &str = include_str!("../../../../../../assets/props/props.json");

models! {
    "backpack"
    "backpack__escolar"
    "backpack__trekking"
    "briefcase"
    "briefcase__executiva"
    "briefcase__mochila-pasta"
    "cane"
    "cane__muleta-canadense"
    "cane__quadripe"
    "handbag"
    "handbag__tote"
    "handbag__transversal"
    "pram"
    "pram__guarda-chuva"
    "pram__passeio"
    "rollator"
    "rollator__sem-assento"
    "rollator__tres-rodas"
    "shoppingbag"
    "shoppingbag__feira"
    "shoppingbag__openomsi"
    "shoppingbag__reutilizavel"
    "suitcase"
    "suitcase__tecido"
    "suitcase__vintage"
    "wheelchair"
    "wheelchair__dobravel"
    "wheelchair__esportiva"
}
