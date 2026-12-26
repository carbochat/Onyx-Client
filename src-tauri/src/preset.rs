//! Preset Ornithe 1.8.9 (versioni fissate e verificate da hash). Esclusi GLA e Polydium.
pub struct Mod {
    pub id: &'static str,
    pub version: &'static str,
    pub file: &'static str,
    pub url: &'static str,
    pub hash: &'static str,
}

/// Progetti mai scaricati, neanche come dipendenze (GLA, Polydium).
pub const EXCLUDED: [&str; 2] = ["I8Eiesvj", "hbSfT032"];

pub const PRESET: &[Mod] = &[
    Mod { id: "wx17t6U9", version: "lerMc8P6", file: "pylon-0.3.3.jar", url: "https://cdn.modrinth.com/data/wx17t6U9/versions/lerMc8P6/pylon-0.3.3.jar", hash: "5879d334b1078b522592b0086a1904eddaf7f5f0f476d09dcec0fc58c6c4a43cfbc0c1b97cdda8eeb16cc1c36adc7e4df756b553e2a63aadeb013e13e052824f" },
    Mod { id: "1yIQcc2b", version: "mFutk3mg", file: "evergreenhud-3.10.6+1.8.9.jar", url: "https://cdn.modrinth.com/data/1yIQcc2b/versions/mFutk3mg/evergreenhud-3.10.6%2B1.8.9.jar", hash: "e63789a954f40c5c6adc8b0ce7d5207bb391d5f959843d587835fd88c5271f95807489f7bb828138cae4025d0cf4890e078a154564b651a04a603856f0fefad1" },
    Mod { id: "QRMV06RW", version: "Cwu0SPxm", file: "argentum-1.3.2.jar", url: "https://cdn.modrinth.com/data/QRMV06RW/versions/Cwu0SPxm/argentum-1.3.2.jar", hash: "cc787ac635c1c68d9c652b33a2948102eae852f768e5f2bbdfffd5fd6f5ec797cf90cd2dd37d882c15f5c0f5683286bfc0eac7dc5ef729f3bc97cf0b5165efd9" },
    Mod { id: "Tc8Lbsu7", version: "KJeG66Gp", file: "argentum-extras-1.3.2.jar", url: "https://cdn.modrinth.com/data/Tc8Lbsu7/versions/KJeG66Gp/argentum-extras-1.3.2.jar", hash: "6450f6cf89be1c77d61ea178888a167cc5cf8173943f22681f56143c754a681bf38848255bb045a7a63f7c7cfb93e0400473b08d343437ba1e2a380ca52ef285" },
    Mod { id: "z4ctq7MO", version: "z9XqHPX4", file: "cera-1.3.2.jar", url: "https://cdn.modrinth.com/data/z4ctq7MO/versions/z9XqHPX4/cera-1.3.2.jar", hash: "162fbe0135ca60eece7a35c32cc543cc55036d088a890899bd3474d7349f3f8cc4f4092e9d25cf4d6e3bad17ef0bcf84c96b4af49da43f38c1b9d66f79e48e1f" },
    Mod { id: "rCItxJku", version: "DpiAzkoT", file: "dynamic-fps-1.0.0.jar", url: "https://cdn.modrinth.com/data/rCItxJku/versions/DpiAzkoT/dynamic-fps-1.0.0.jar", hash: "cdb102401ef2700d6df415a03a18dec98ea2100f3ed53a931c718d208b7e301e8dea148a20697c576929484c3eee0a42af19be85d9424da73d62ab326a60eead" },
    Mod { id: "VIiRf1ei", version: "hYWAFIpP", file: "Sarcio-1.2.1.jar", url: "https://cdn.modrinth.com/data/VIiRf1ei/versions/hYWAFIpP/Sarcio-1.2.1.jar", hash: "27fc39ca7d2187310298d6cfe93d6bb54821475c612a1102ed05c2380c79af6b7d0ae069add0b4f5543823b784371f1deb6abe5e510264e7e11438142ee77054" },
    Mod { id: "soundfix", version: "", file: "soundfix-1.2.0+mc1.8.9.jar", url: "https://github.com/saadndm/soundfix/releases/download/v1.2.0/soundfix-1.2.0%2Bmc1.8.9.jar", hash: "93b5bd340bc0dd150f375b9b6bdd2f35600a44d6593a1524cf0ed81d427d5054" },
    Mod { id: "starlight", version: "", file: "starlight-1.0.1+1.8.9.jar", url: "https://github.com/Polyfrost/Legacy-Starlight/releases/download/v1.0.1/starlight-1.0.1%2B1.8.9.jar", hash: "dacd07ad1471d29c80ed43df0c5cbd4a54fb128a4d326587eb94056a0ea3d0dd" },
    Mod { id: "zvNzKfGF", version: "LQj9vOzN", file: "asynclogger-2.2.3+1.8.9-ornithe.jar", url: "https://cdn.modrinth.com/data/zvNzKfGF/versions/LQj9vOzN/asynclogger-2.2.3%2B1.8.9-ornithe.jar", hash: "95a4cd70e945acced55aa2261640889594d5923720a888ca192fc4f2301f3626b1ab4f58c7a5014c6a0d83db653542209aea4086f7652049a70034b2678e4c6d" },
    Mod { id: "mL0gJygK", version: "tJQcfbYI", file: "exploint-1.1.0+mc1.8.9.jar", url: "https://cdn.modrinth.com/data/mL0gJygK/versions/tJQcfbYI/exploint-1.1.0%2Bmc1.8.9.jar", hash: "0b373454ffd89c906e3f7882b331f310fcc14328910a4d0bad564fdfdcc427231750281133cf3ea70b0eff3d508b49555a20b7115fddeced418d17774066669f" },
    Mod { id: "UlfKEvQE", version: "MhGkEwKe", file: "sciophobia-1.2.6+1.8.9-fabric.jar", url: "https://cdn.modrinth.com/data/UlfKEvQE/versions/MhGkEwKe/sciophobia-1.2.6%2B1.8.9-fabric.jar", hash: "57730f95280e671abfb4ca7696589cb79aaede6e2ed5ac3bd9c129a5bd78b7eb5f4a8ced2aaeae305ed0b2b8dacad6f702a7589860992e42b63e1710693a2ef7" },
    Mod { id: "XDGYMuZ6", version: "LvjrLQ4H", file: "slipstream-1.8.9-fabric-0.3.1.jar", url: "https://cdn.modrinth.com/data/XDGYMuZ6/versions/LvjrLQ4H/slipstream-1.8.9-fabric-0.3.1.jar", hash: "345f7bb0104278886baaff6e52405d2aee6fa705e65fd0bb418088b2c5a3d6af07c2396c75522eb33d4b4f6220ab56ea83f8e38b26bf35b1fc4a3ca9cdccd601" },
    Mod { id: "7ZoK90Xo", version: "ZKOItDNB", file: "WindowsPriorityBoost-1.0.0.jar", url: "https://cdn.modrinth.com/data/7ZoK90Xo/versions/ZKOItDNB/WindowsPriorityBoost-1.0.0.jar", hash: "ff6d522295a0d80ead6dbce4d7d4823aa07c6e81110b4835e44f884849665d49f675e5a88f08e23b966e76bbd34cc56f5e54d2a66a2fd8fcdd512c880fa5d2d5" },
    Mod { id: "EHGtwpJv", version: "hZiJswqZ", file: "ornithe-standard-libraries-0.22.2.jar", url: "https://cdn.modrinth.com/data/EHGtwpJv/versions/hZiJswqZ/ornithe-standard-libraries-0.22.2.jar", hash: "fb51948c30a15a4693fb8e511c4cd57007c5233b73652af3e884ff99ad0ba29658aa6d2814a3695d7093bfb4bb905351d20470bd311259640e9f1bdeea865725" },
    Mod { id: "AibBIVmj", version: "pAOVQ9ZH", file: "OneConfig-1.8.9-ornithe-1.12.1.jar", url: "https://cdn.modrinth.com/data/AibBIVmj/versions/pAOVQ9ZH/OneConfig-1.8.9-ornithe-1.12.1.jar", hash: "89637a1a17bbb03dbb4d8d0b115dfd59f5769ecb09ac355222f6755d8b1ffeaaac474864aae29d4ff1de32a5fcb34d26a01089db79d60ded533545d3e434a512" },
    Mod { id: "eHe8QhtD", version: "WeEosnI4", file: "polycompose-1.8.9-ornithe-3.2.2.jar", url: "https://cdn.modrinth.com/data/eHe8QhtD/versions/WeEosnI4/polycompose-1.8.9-ornithe-3.2.2.jar", hash: "26a43f2b6fe24ee7d88c6b361a692a1c1e8ad59cb2c70866cff0a3c7904bd7acf8c36b63cd9d82691110b9a5272105b654783cbe65d5dd9ec622bb7fa6f6ee9f" },
    Mod { id: "fabric-language-kotlin", version: "", file: "fabric-language-kotlin-1.14.4+kotlin.2.5.0.jar", url: "https://github.com/FabricMC/fabric-language-kotlin/releases/download/1.14.4%2Bkotlin.2.5.0/fabric-language-kotlin-1.14.4%2Bkotlin.2.5.0.jar", hash: "d26682a52384a51f63d5e052e62d18629c4465edaa39a6d2d094046a3add277b" },
];
