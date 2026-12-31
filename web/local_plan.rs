//! Fixed local pilot. Cloud catalog entries and query parameters cannot add files.
pub const MODEL: &str = "qwen3-4b-pilot:q4_k_m";
pub const REVISION: &str = "bc640142c66e1fdd12af0bd68f40445458f3869b";
pub const FILES: [(&str, i64, &str); 3] = [
    (
        "llama-b13799-bin-win-cuda-13.5-x64.zip",
        230_873_930,
        "571974aa30b8930af61d55cbd591d9906daea97d881cbbf9e3c77eb0d9ddab08",
    ),
    (
        "cudart-llama-bin-win-cuda-13.5-x64.zip",
        426_314_199,
        "c2bf4cc202bfbaaa7a0b75f5082457c3811326947bb216059b72839d844e9cba",
    ),
    (
        "Qwen3-4B-Q4_K_M.gguf",
        2_497_280_256,
        "7485fe6f11af29433bc51cab58009521f205840f5b4ae3a32fa7f92e8534fdf5",
    ),
];
pub const TOTAL: i64 = FILES[0].1 + FILES[1].1 + FILES[2].1;
