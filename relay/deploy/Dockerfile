# Build:  docker build -f relay/deploy/Dockerfile -t pedalmate-relay .   (from the repository root)
# Run:    docker run --rm -p 9100:9100 pedalmate-relay --operator "Your name or club"
# For the internet, put Caddy in front (relay/deploy/Caddyfile) and add
# --trusted-proxy with Caddy's address on the Docker network.
FROM rust:1.100-slim AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p pedalmate-relay --bin pedalmate-relay

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=build /src/target/release/pedalmate-relay /pedalmate-relay
EXPOSE 9100
# Nothing is written to disk, so the container can be read-only.
ENTRYPOINT ["/pedalmate-relay", "--listen", "0.0.0.0:9100"]
