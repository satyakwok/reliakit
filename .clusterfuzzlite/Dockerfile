# ClusterFuzzLite build image: nightly Rust with cargo-fuzz preinstalled.
# Pinned to a digest; Dependabot proposes updates.
FROM gcr.io/oss-fuzz-base/base-builder-rust@sha256:7fdc970718a07947e79c44590bd26503ed46eb7c691fbef0214f7a9278c1d089
COPY . $SRC/reliakit
WORKDIR $SRC/reliakit
COPY .clusterfuzzlite/build.sh $SRC/
