# ClusterFuzzLite build image: nightly Rust with cargo-fuzz preinstalled.
# Pinned to a digest; Dependabot proposes updates.
FROM gcr.io/oss-fuzz-base/base-builder-rust@sha256:51f55e3806c7f4d44e012d9bf054662428f58e68cfbf83c8d819cdef57fe08bd
COPY . $SRC/reliakit
WORKDIR $SRC/reliakit
COPY .clusterfuzzlite/build.sh $SRC/
