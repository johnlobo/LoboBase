FROM rust:1-slim-bookworm AS build
WORKDIR /src
COPY Cargo.toml ./
COPY src ./src
COPY assets ./assets
FROM build AS test
RUN cargo test

FROM build AS release
RUN cargo build --release

FROM debian:bookworm-slim
COPY --from=docker:29-cli /usr/local/bin/docker /usr/local/bin/docker
COPY --from=release /src/target/release/panel /usr/local/bin/panel
CMD ["panel"]
