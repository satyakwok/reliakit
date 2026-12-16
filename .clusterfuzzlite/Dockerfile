# ClusterFuzzLite build image: nightly Rust with cargo-fuzz preinstalled.
# Pinned to a digest; Dependabot proposes updates.
FROM gcr.io/oss-fuzz-base/base-builder-rust@sha256:556a4635245ff76819ef848bb2247bc8e79d4c0310bf78627f8fe4af6d39da37
COPY . $SRC/reliakit
WORKDIR $SRC/reliakit
COPY .clusterfuzzlite/build.sh $SRC/
