# ClusterFuzzLite build image: nightly Rust with cargo-fuzz preinstalled.
# Pinned to a digest; Dependabot proposes updates.
FROM gcr.io/oss-fuzz-base/base-builder-rust@sha256:f17ba485c16f614eb1d19f8ca89bf8904b5ce6416f9a367617cd65e5107bf749
COPY . $SRC/reliakit
WORKDIR $SRC/reliakit
COPY .clusterfuzzlite/build.sh $SRC/
