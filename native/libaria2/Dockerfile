FROM ubuntu:22.04@sha256:b000e69a50ff940390233025e7a337fb8469b509e2334fa4d018ac30f3e18cdb

RUN apt-get update -qq \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
      binutils-mingw-w64-x86-64=2.38-3ubuntu1+9build1 \
      g++-mingw-w64-x86-64-posix=10.3.0-14ubuntu1+24.3 \
      gcc-mingw-w64-x86-64-posix=10.3.0-14ubuntu1+24.3 \
      gcc-mingw-w64-x86-64-posix-runtime=10.3.0-14ubuntu1+24.3 \
      mingw-w64-x86-64-dev=8.0.0-1 \
      make=4.3-4.1build1 pkg-config=0.29.2-1ubuntu3 xz-utils=5.2.5-2ubuntu1.2 \
    && update-alternatives --set x86_64-w64-mingw32-g++ /usr/bin/x86_64-w64-mingw32-g++-posix \
    && rm -rf /var/lib/apt/lists/*
