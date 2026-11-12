# WORKSPACE
# Master Bazel Workspace specification for AetherUX Open-Source Platform
# Governs hermetic compiler toolchains and dependencies pools for the OSS community.

workspace(name = "aether_ux")

load("@bazel_tools//tools/build_defs/repo:http.bzl", "http_archive")

# =========================================================================
# 1. IMPORT OFFICIAL BAZEL RUST RULES (rules_rust)
# Integrates standard, sandboxed compilers, toolchains, and registries!
# =========================================================================
http_archive(
    name = "rules_rust",
    sha256 = "66f7d0c6495f265b7501b1dbd83fbcfdc21e3f8b0eb13e00cfbe31d6bf39c017",
    urls = [
        "https://github.com/bazelbuild/rules_rust/releases/download/0.23.0/rules_rust-v0.23.0.tar.gz",
    ],
)

load("@rules_rust//rust:repositories.bzl", "rules_rust_dependencies", "rust_register_toolchains")

# Seed standard native rustc LLVM compiler bindings
rules_rust_dependencies()

# Register the standard stable compiler toolchain targeting Rust Edition 2021!
rust_register_toolchains(edition = "2021")

# =========================================================================
# 2. SEED CARGO CRATES UNIVERSE REGISTRY
# The community package manager. It automatically, hermetically resolves,
# downloads, and builds all dynamic cargo dependencies pools natively!
# =========================================================================
load("@rules_rust//crate_universe:repositories.bzl", "crate_universe_dependencies")
crate_universe_dependencies()

load("@rules_rust//crate_universe:defs.bzl", "crates_repository")

crates_repository(
    name = "crate_index",
    cargo_lockfile = "//protocol/rust-transcoder:Cargo.lock",
    manifests = [
        "//protocol/rust-transcoder:Cargo.toml",
    ],
)

load("@crate_index//:defs.bzl", "crate_repositories")
crate_repositories()
