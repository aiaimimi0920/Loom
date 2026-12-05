use serde::{Deserialize, Serialize};

use super::files::validate_name;
use super::ModelError;

#[derive(Serialize)]
pub(super) struct Recommendation {
    pub id: &'static str,
    pub name: &'static str,
    pub family: &'static str,
    pub params: &'static str,
    pub quant: &'static str,
    pub category: &'static str,
    pub file: &'static str,
    pub sha256: &'static str,
    pub bytes: u64,
    #[serde(skip)]
    url: &'static str,
}

pub(super) const CATALOG: &[Recommendation] = &[
    Recommendation {
        id: "qwen25-05b",
        name: "Qwen2.5 0.5B Instruct",
        family: "Qwen",
        params: "0.5B",
        quant: "Q4_K_M",
        category: "lightweight",
        file: "qwen2.5-0.5b-instruct-q4_k_m.gguf",
        bytes: 491_400_032,
        sha256: "74a4da8c9fdbcd15bd1f6d01d621410d31c6fc00986f5eb687824e7b93d7a9db",
        url: "https://huggingface.co/Qwen/Qwen2.5-0.5B-Instruct-GGUF/resolve/9217f5db79a29953eb74d5343926648285ec7e67/qwen2.5-0.5b-instruct-q4_k_m.gguf",
    },
    Recommendation {
        id: "qwen3-06b",
        name: "Qwen3 0.6B",
        family: "Qwen",
        params: "0.6B",
        quant: "Q8_0",
        category: "lightweight",
        file: "Qwen3-0.6B-Q8_0.gguf",
        bytes: 804_753_632,
        sha256: "361cc68159042c36ebff7715dc5a2e4612153e88f3e9c9c234820849d6dc9e1d",
        url: "https://huggingface.co/ggml-org/Qwen3-0.6B-GGUF/resolve/afe8ad3577aa22500b3cd1c880f153b3b0e1cae8/Qwen3-0.6B-Q8_0.gguf",
    },
    Recommendation {
        id: "gemma3-1b",
        name: "Gemma 3 1B IT",
        family: "Gemma",
        params: "1B",
        quant: "Q4_K_M",
        category: "lightweight",
        file: "gemma-3-1b-it-Q4_K_M.gguf",
        bytes: 806_058_240,
        sha256: "8ccc5cd1f1b3602548715ae25a66ed73fd5dc68a210412eea643eb20eb75a135",
        url: "https://huggingface.co/ggml-org/gemma-3-1b-it-GGUF/resolve/f9c28bcd85737ffc5aef028638d3341d49869c27/gemma-3-1b-it-Q4_K_M.gguf",
    },
    Recommendation {
        id: "llama32-1b",
        name: "Llama 3.2 1B Instruct",
        family: "Llama",
        params: "1B",
        quant: "Q4_K_M",
        category: "lightweight",
        file: "Llama-3.2-1B-Instruct-Q4_K_M.gguf",
        bytes: 807_694_464,
        sha256: "6f85a640a97cf2bf5b8e764087b1e83da0fdb51d7c9fab7d0fece9385611df83",
        url: "https://huggingface.co/bartowski/Llama-3.2-1B-Instruct-GGUF/resolve/067b946cf014b7c697f3654f621d577a3e3afd1c/Llama-3.2-1B-Instruct-Q4_K_M.gguf",
    },
    Recommendation {
        id: "qwen25-15b",
        name: "Qwen2.5 1.5B Instruct",
        family: "Qwen",
        params: "1.5B",
        quant: "Q4_K_M",
        category: "translation",
        file: "qwen2.5-1.5b-instruct-q4_k_m.gguf",
        bytes: 1_117_320_736,
        sha256: "6a1a2eb6d15622bf3c96857206351ba97e1af16c30d7a74ee38970e434e9407e",
        url: "https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF/resolve/91cad51170dc346986eccefdc2dd33a9da36ead9/qwen2.5-1.5b-instruct-q4_k_m.gguf",
    },
    Recommendation {
        id: "deepseek-r1-15b",
        name: "DeepSeek R1 Distill 1.5B",
        family: "DeepSeek",
        params: "1.5B",
        quant: "Q4_K_M",
        category: "reasoning",
        file: "DeepSeek-R1-Distill-Qwen-1.5B-Q4_K_M.gguf",
        bytes: 1_117_320_800,
        sha256: "1741e5b2d062b07acf048bf0d2c514dadf2a48f94e2b4aa0cfe069af3838ee2f",
        url: "https://huggingface.co/bartowski/DeepSeek-R1-Distill-Qwen-1.5B-GGUF/resolve/9cc28b17e86fa2415fcb070f8ee5ec27c965aa61/DeepSeek-R1-Distill-Qwen-1.5B-Q4_K_M.gguf",
    },
    Recommendation {
        id: "qwen3-17b",
        name: "Qwen3 1.7B",
        family: "Qwen",
        params: "1.7B",
        quant: "Q4_K_M",
        category: "translation",
        file: "Qwen3-1.7B-Q4_K_M.gguf",
        bytes: 1_282_439_264,
        sha256: "d2387ca2dbfee2ffabce7120d3770dadca0b293052bc2f0e138fdc940d9bc7b5",
        url: "https://huggingface.co/ggml-org/Qwen3-1.7B-GGUF/resolve/daeb8e2d528a760970442092f6bf1e55c3b659eb/Qwen3-1.7B-Q4_K_M.gguf",
    },
    Recommendation {
        id: "smollm3-3b",
        name: "SmolLM3 3B",
        family: "SmolLM",
        params: "3B",
        quant: "Q4_K_M",
        category: "general",
        file: "SmolLM3-Q4_K_M.gguf",
        bytes: 1_915_305_312,
        sha256: "8334b850b7bd46238c16b0c550df2138f0889bf433809008cc17a8b05761863e",
        url: "https://huggingface.co/ggml-org/SmolLM3-3B-GGUF/resolve/4965cb60b150737b68a0408c36aeefb65078f894/SmolLM3-Q4_K_M.gguf",
    },
    Recommendation {
        id: "llama32-3b",
        name: "Llama 3.2 3B Instruct",
        family: "Llama",
        params: "3B",
        quant: "Q4_K_M",
        category: "general",
        file: "Llama-3.2-3B-Instruct-Q4_K_M.gguf",
        bytes: 2_019_377_696,
        sha256: "6c1a2b41161032677be168d354123594c0e6e67d2b9227c84f296ad037c728ff",
        url: "https://huggingface.co/bartowski/Llama-3.2-3B-Instruct-GGUF/resolve/5ab33fa94d1d04e903623ae72c95d1696f09f9e8/Llama-3.2-3B-Instruct-Q4_K_M.gguf",
    },
    Recommendation {
        id: "qwen25-3b",
        name: "Qwen2.5 3B Instruct",
        family: "Qwen",
        params: "3B",
        quant: "Q4_K_M",
        category: "translation",
        file: "qwen2.5-3b-instruct-q4_k_m.gguf",
        bytes: 2_104_932_768,
        sha256: "626b4a6678b86442240e33df819e00132d3ba7dddfe1cdc4fbb18e0a9615c62d",
        url: "https://huggingface.co/Qwen/Qwen2.5-3B-Instruct-GGUF/resolve/7dabda4d13d513e3e842b20f0d435c732f172cbe/qwen2.5-3b-instruct-q4_k_m.gguf",
    },
    Recommendation {
        id: "qwen25-coder-3b",
        name: "Qwen2.5 Coder 3B Instruct",
        family: "Qwen",
        params: "3B",
        quant: "Q4_K_M",
        category: "coding",
        file: "qwen2.5-coder-3b-instruct-q4_k_m.gguf",
        bytes: 2_104_932_800,
        sha256: "724fb256bec1ff062b2f65e4569e871ad2e95ab2a3989723d1769c54294730b7",
        url: "https://huggingface.co/Qwen/Qwen2.5-Coder-3B-Instruct-GGUF/resolve/f74adce6aa16316c625447af059dbebe4983757c/qwen2.5-coder-3b-instruct-q4_k_m.gguf",
    },
    Recommendation {
        id: "gemma3-4b",
        name: "Gemma 3 4B IT",
        family: "Gemma",
        params: "4B",
        quant: "Q4_K_M",
        category: "general",
        file: "gemma-3-4b-it-Q4_K_M.gguf",
        bytes: 2_489_757_856,
        sha256: "882e8d2db44dc554fb0ea5077cb7e4bc49e7342a1f0da57901c0802ea21a0863",
        url: "https://huggingface.co/ggml-org/gemma-3-4b-it-GGUF/resolve/d0976223747697cb51e056d85c532013931fe52e/gemma-3-4b-it-Q4_K_M.gguf",
    },
    Recommendation {
        id: "qwen3-4b",
        name: "Qwen3 4B",
        family: "Qwen",
        params: "4B",
        quant: "Q4_K_M",
        category: "general",
        file: "Qwen3-4B-Q4_K_M.gguf",
        bytes: 2_497_280_640,
        sha256: "ab27b9bfa375a178d6cba48f3ad892b94b7739659dcc7aae8058ce0ffed6b328",
        url: "https://huggingface.co/ggml-org/Qwen3-4B-GGUF/resolve/2f3b082b1356a6123f7ed71e65aea340da25d53c/Qwen3-4B-Q4_K_M.gguf",
    },
    Recommendation {
        id: "qwen25-7b",
        name: "Qwen2.5 7B Instruct",
        family: "Qwen",
        params: "7B",
        quant: "Q4_K_M",
        category: "general",
        file: "Qwen2.5-7B-Instruct-Q4_K_M.gguf",
        bytes: 4_683_074_240,
        sha256: "65b8fcd92af6b4fefa935c625d1ac27ea29dcb6ee14589c55a8f115ceaaa1423",
        url: "https://huggingface.co/bartowski/Qwen2.5-7B-Instruct-GGUF/resolve/8911e8a47f92bac19d6f5c64a2e2095bd2f7d031/Qwen2.5-7B-Instruct-Q4_K_M.gguf",
    },
    Recommendation {
        id: "deepseek-r1-7b",
        name: "DeepSeek R1 Distill 7B",
        family: "DeepSeek",
        params: "7B",
        quant: "Q4_K_M",
        category: "reasoning",
        file: "DeepSeek-R1-Distill-Qwen-7B-Q4_K_M.gguf",
        bytes: 4_683_073_504,
        sha256: "731ece8d06dc7eda6f6572997feb9ee1258db0784827e642909d9b565641937b",
        url: "https://huggingface.co/bartowski/DeepSeek-R1-Distill-Qwen-7B-GGUF/resolve/361004151d4f4f6b446dc5e6d46fbf4422a80d5f/DeepSeek-R1-Distill-Qwen-7B-Q4_K_M.gguf",
    },
];

const RUNTIME: Recommendation = Recommendation {
    id: "llama-win-cpu",
    name: "llama.cpp b12977 Windows x64 CPU",
    family: "llama.cpp",
    params: "CPU",
    quant: "x64",
    category: "runtime",
    file: "llama-b12977-bin-win-cpu-x64.zip",
    bytes: 25_598_865,
    sha256: "1c61e1b217253870cd32b1f8b066c8d9873776b30a3f26720f33468361dd78f8",
    url: "https://github.com/ggml-org/llama.cpp/releases/download/b12977/llama-b12977-bin-win-cpu-x64.zip",
};

pub(super) fn runtime_available() -> bool {
    cfg!(all(windows, target_arch = "x86_64"))
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
enum DownloadRequest {
    Recommended { id: String },
    Custom { url: String, sha256: Option<String> },
    Runtime,
}

pub(super) struct Asset {
    pub file: String,
    pub url: reqwest::Url,
    pub sha256: Option<String>,
    pub size: Option<u64>,
    pub runtime: bool,
}

impl Asset {
    pub fn from_request(value: serde_json::Value) -> Result<Self, ModelError> {
        let request = serde_json::from_value(value)
            .map_err(|_| ModelError::Invalid("invalid model download request"))?;
        match request {
            DownloadRequest::Recommended { id } => {
                let info = CATALOG
                    .iter()
                    .find(|item| item.id == id)
                    .ok_or(ModelError::Invalid("unknown recommended model"))?;
                Ok(Self::pinned(info, false))
            }
            DownloadRequest::Runtime if runtime_available() => Ok(Self::pinned(&RUNTIME, true)),
            DownloadRequest::Runtime => Err(ModelError::Invalid(
                "one-click runtime installation is not supported on this platform",
            )),
            DownloadRequest::Custom { url, sha256 } => {
                if url.len() > 4096 {
                    return Err(ModelError::Invalid("model download URL is too long"));
                }
                let url = reqwest::Url::parse(&url)
                    .map_err(|_| ModelError::Invalid("invalid download URL"))?;
                if url.scheme() != "https"
                    || url.host().is_none()
                    || !url.username().is_empty()
                    || url.password().is_some()
                    || url
                        .host_str()
                        .is_some_and(loom_security::network::host_is_loopback_literal)
                {
                    return Err(ModelError::Invalid(
                        "download URL must be public, credential-free HTTPS",
                    ));
                }
                if url.fragment().is_some() {
                    return Err(ModelError::Invalid(
                        "model download URL cannot contain a fragment",
                    ));
                }
                let file = url
                    .path_segments()
                    .and_then(|mut segments| segments.next_back())
                    .ok_or(ModelError::Invalid(
                        "download URL must have a GGUF filename",
                    ))?
                    .to_owned();
                validate_name(&file)?;
                let sha256 = sha256.map(|hash| hash.to_ascii_lowercase());
                if sha256.as_ref().is_some_and(|hash| {
                    hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit())
                }) {
                    return Err(ModelError::Invalid(
                        "SHA-256 must contain 64 hexadecimal characters",
                    ));
                }
                Ok(Self {
                    file,
                    url,
                    sha256,
                    size: None,
                    runtime: false,
                })
            }
        }
    }

    fn pinned(info: &Recommendation, runtime: bool) -> Self {
        Self {
            file: info.file.into(),
            url: reqwest::Url::parse(info.url).expect("catalog URL is valid"),
            sha256: Some(info.sha256.into()),
            size: Some(info.bytes),
            runtime,
        }
    }
}
