# Pre-baked Daytona base image for fast Mango Harness checks.
# Built once per toolchain/Dockerfile revision by `scripts/check-daytona.sh`.
FROM debian:trixie-slim

ARG RUST_TOOLCHAIN=1.99.1
ENV DEBIAN_FRONTEND=noninteractive

RUN apt-get update -qq \
    && apt-get install -y -qq --no-install-recommends \
        ca-certificates \
        curl \
        git \
        build-essential \
        pkg-config \
        mold \
        python3 \
        zip \
        unzip \
        libvulkan1 \
        libwayland-dev \
        libxkbcommon-dev \
        mesa-vulkan-drivers \
        poppler-utils \
        ffmpeg \
        libgstreamer1.0-0 \
        libgstreamer-plugins-base1.0-0 \
        gstreamer1.0-plugins-base \
        gstreamer1.0-plugins-good \
        gstreamer1.0-plugins-bad \
        gstreamer1.0-libav \
        libasound2-dev \
        libudev-dev \
    && rm -rf /var/lib/apt/lists/*

RUN useradd -m -s /bin/bash runner \
    && mkdir -p /home/runner/repo /home/runner/.cargo \
    && printf '[target.x86_64-unknown-linux-gnu]\nrustflags = ["-C", "link-arg=-fuse-ld=mold"]\n' \
        > /home/runner/.cargo/config.toml \
    && chown -R runner:runner /home/runner

USER runner
ENV HOME=/home/runner
ENV PATH=/home/runner/.cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin

RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
    | sh -s -- -y --default-toolchain "${RUST_TOOLCHAIN}" --component rustfmt,clippy \
    && rustc --version \
    && cargo --version \
    && mold --version \
    && printf 'v3:%s\n' "${RUST_TOOLCHAIN}" > /home/runner/.mh-bootstrap-stamp

WORKDIR /home/runner/repo
