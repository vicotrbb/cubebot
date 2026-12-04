FROM rust:1.96.0-bookworm AS build
WORKDIR /src
ENV CARGO_INCREMENTAL=0
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY apps/orchestrator ./apps/orchestrator
COPY apps/agent ./apps/agent
COPY apps/sandbox ./apps/sandbox
COPY modules ./modules
# The cache mount is not part of the image, so the binary is copied out to /out.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --locked --release -p cubebot-agent --bin cubebot-agent \
    && install -D target/release/cubebot-agent /out/cubebot-agent

# One image for both runtimes: kvm's read-only root (init is `cubebot-agent guest`), or run as `cubebot-agent container`.
FROM debian:bookworm-slim
# Xvfb is the outer display only the arbiter reaches; Xephyr, nested without XTEST, is the tool user's.
# Chromium runs as the browser user, 10002, whose profile the tool user cannot read.
# The tool user is not root, so pip and npm install into ~/.local.
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
        git curl wget python3 python-is-python3 python3-pip python3-venv pipx \
        build-essential ripgrep jq openssh-client \
        unzip zip xz-utils file less nano procps sqlite3 xdg-utils \
        xvfb xserver-xephyr openbox xwallpaper chromium \
        tint2 lxterminal pcmanfm l3afpad chocolate-doom freedoom \
        xfonts-base fonts-dejavu-core \
    && rm -rf /var/lib/apt/lists/* \
    && install -d -m 0755 /var/lib/cubebot \
    && groupadd -g 10001 tool && useradd -u 10001 -g 10001 -M -d /var/lib/cubebot/workspace -s /bin/bash tool \
    && groupadd -g 10002 browser \
    && useradd -u 10002 -g 10002 -M -d /var/lib/cubebot/browser -s /usr/sbin/nologin browser
# Debian's Node.js is end-of-life; Node, gh and uv are the vendors' builds, checked against their published checksums.
ARG NODE_VERSION=26.14.0
ARG GH_VERSION=2.106.1
ARG UV_VERSION=0.13.12
ARG PNPM_VERSION=12.26.0
RUN set -eu; \
    case "$(dpkg --print-architecture)" in \
        amd64) node=x64 gh=amd64 uv=x86_64 \
            node_sum=9d71dc178e15eb59247e7acfc863b1ad501d0c8feffbec81ff775d43cfb0e8f1 \
            gh_sum=1bbab1a7006c882dcfb729ea48dd592958b0a681b38da26692018f941955266d \
            uv_sum=0bc2e0afabc7791518b20545e54bc5dec8c401b4063ce4b5060133a73210f8ee ;; \
        arm64) node=arm64 gh=arm64 uv=aarch64 \
            node_sum=99064162db575e6a4cf77a6c34ea278b41d535808078766ec6ebd833915e872b \
            gh_sum=b661012cb007e5bb27ddc95946c1a4280d266f93af0c99cae7623b7480b72024 \
            uv_sum=33566e9a9736a658745e843cae59e9d749c46b370ec1a96394a1bbae4cfc64bc ;; \
        *) echo "unsupported architecture" >&2; exit 1 ;; \
    esac; \
    fetch() { curl -fsSLo "$1" "$2" && echo "$3  $1" | sha256sum -c -; }; \
    cd /tmp; \
    fetch node.tar.xz "https://nodejs.org/dist/v$NODE_VERSION/node-v$NODE_VERSION-linux-$node.tar.xz" "$node_sum"; \
    tar -xJf node.tar.xz -C /usr/local --strip-components=1 --no-same-owner \
        --exclude='*/CHANGELOG.md' --exclude='*/README.md' --exclude='*/LICENSE'; \
    fetch gh.tar.gz "https://github.com/cli/cli/releases/download/v$GH_VERSION/gh_${GH_VERSION}_linux_$gh.tar.gz" "$gh_sum"; \
    tar -xzf gh.tar.gz -C /usr/local/bin --strip-components=2 --no-same-owner "gh_${GH_VERSION}_linux_$gh/bin/gh"; \
    fetch uv.tar.gz "https://github.com/astral-sh/uv/releases/download/$UV_VERSION/uv-$uv-unknown-linux-gnu.tar.gz" "$uv_sum"; \
    tar -xzf uv.tar.gz -C /usr/local/bin --strip-components=1 --no-same-owner; \
    npm install --global --prefix /usr/local "pnpm@$PNPM_VERSION"; \
    rm -rf /tmp/* /root/.npm
COPY apps/agent/wallpaper.jpg /usr/share/cubebot/wallpaper.jpg
# A person's login must not leave a password in the profile on the workspace disk, which the agent's tools can read.
COPY apps/agent/chromium-policy.json /etc/chromium/policies/managed/cubebot.json
COPY apps/agent/desktop/chromium-flags /etc/chromium.d/cubebot
COPY apps/agent/desktop/tint2rc /etc/xdg/tint2/tint2rc
COPY apps/agent/desktop/doom /usr/local/bin/doom
COPY apps/agent/desktop/doom.desktop /usr/share/applications/cubebot-doom.desktop
COPY apps/agent/desktop/pip.conf /etc/pip.conf
# Node from /usr/local reads its global config from /usr/local/etc.
COPY apps/agent/desktop/npmrc /usr/local/etc/npmrc
COPY apps/agent/desktop/gitconfig /etc/gitconfig
COPY --from=build /out/cubebot-agent /usr/local/bin/
# Last, so they never invalidate a cached layer.
ARG CUBEBOT_VERSION=dev
ARG CUBEBOT_REVISION=unknown
ARG CUBEBOT_CREATED=unknown
LABEL org.opencontainers.image.title="Cubebot agent" \
      org.opencontainers.image.description="One persistent Cubebot agent: its Rust runtime, tools and desktop, run directly in the container runtime or as the root filesystem of a KVM guest." \
      org.opencontainers.image.url="https://cubebot.io" \
      org.opencontainers.image.source="https://github.com/vicotrbb/cubebot" \
      org.opencontainers.image.documentation="https://github.com/vicotrbb/cubebot/blob/main/README.md" \
      org.opencontainers.image.vendor="Cubebot" \
      org.opencontainers.image.licenses="Apache-2.0" \
      org.opencontainers.image.base.name="docker.io/library/debian:bookworm-slim" \
      org.opencontainers.image.version="$CUBEBOT_VERSION" \
      org.opencontainers.image.revision="$CUBEBOT_REVISION" \
      org.opencontainers.image.created="$CUBEBOT_CREATED" \
      dev.orbstack.icon="https://raw.githubusercontent.com/vicotrbb/cubebot/main/apps/web/public/icons/icon-512.png"
