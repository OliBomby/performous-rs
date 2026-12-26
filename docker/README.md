# Linux packages

Run these commands from the project root on a Linux host with Docker.

```sh
docker build --build-arg OS_VERSION=24.04 -f docker/Dockerfile.ubuntu -t performous-build docker
docker run --rm -v "$PWD:/src" performous-build
```

The container runs `cargo dist linux` and packages the installation under
`target/packages`. For Debian, use `Dockerfile.debian` and `OS_VERSION=trixie`.
For Fedora, use `Dockerfile.fedora` and `OS_VERSION=43`. Set
`-e PERFORMOUS_VERSION=2.0.0-dev` on the container to override the package version.
