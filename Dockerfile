# SimuLancer server image: the static binary plus git (projects are git
# repositories) on a minimal Alpine base, with the documentation next to the
# binary, served at /docs/.
#
#   docker build -t simulancer .
#   docker run -d -p 8080:8080 -v simulancer-data:/data simulancer
#
# /data/projects holds the projects (none in an empty volume: they start
# from templates); /data/runs holds results. People sign in: the first
# account takes the code in `docker logs`. See docs/deploy.md.

FROM rust:1-alpine AS build
RUN apk add --no-cache musl-dev python3
WORKDIR /src
COPY . .
# Alpine's Rust targets musl, so this is a static binary.
RUN cargo build --release --locked -p simulancer \
 && cp target/release/simulancer /simulancer \
 && python3 packaging/third_party_licenses.py "$(uname -m)-unknown-linux-musl" /THIRD-PARTY-LICENSES.txt

# The documentation, with its fonts downloaded, so the help works without
# internet.
FROM python:3.12-alpine AS docs
WORKDIR /src
COPY requirements-docs.txt mkdocs.yml ./
COPY docs docs
COPY mkdocs_hooks mkdocs_hooks
# The Python package's reference comes from its docstrings.
COPY python/src python/src
RUN pip install --no-cache-dir -r requirements-docs.txt \
 && SIMULANCER_OFFLINE_DOCS=true DISABLE_MKDOCS_2_WARNING=true mkdocs build --strict -d /site

FROM alpine:3
RUN apk add --no-cache git \
 && mkdir -p /data \
 && chown 65532:65532 /data \
 && ln -s /opt/simulancer/simulancer /usr/local/bin/simulancer
# The server looks for the documentation in a docs folder next to the binary.
COPY --from=build /simulancer /opt/simulancer/simulancer
COPY --from=build /THIRD-PARTY-LICENSES.txt /opt/simulancer/
COPY LICENSE-MIT LICENSE-APACHE /opt/simulancer/
COPY --from=docs /site /opt/simulancer/docs
USER 65532:65532
ENV HOME=/data
EXPOSE 8080
VOLUME ["/data"]
ENTRYPOINT ["simulancer"]
CMD ["serve", "--data", "/data", "--host", "0.0.0.0", "--port", "8080"]
