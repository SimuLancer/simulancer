# About

## License

SimuLancer is licensed under either of the
[Apache License 2.0](https://github.com/castle-suite/SimuLancer/blob/main/LICENSE-APACHE) or the
[MIT license](https://github.com/castle-suite/SimuLancer/blob/main/LICENSE-MIT), at your option.

The downloads and the Docker image come with the licenses of the software built into them, in
`THIRD-PARTY-LICENSES.txt`.

The [Python package](python/index.md) has the
[MIT license](https://github.com/castle-suite/SimuLancer/blob/main/python/LICENSE).

## Credits

SimuLancer is written in Rust. The command line uses [clap](https://github.com/clap-rs/clap),
the model files are read with [serde](https://serde.rs) and
[serde-saphyr](https://github.com/bourumir-wyngs/serde-saphyr), the web server runs on
[axum](https://github.com/tokio-rs/axum) and [Tokio](https://tokio.rs), and project
documentation is rendered with [pulldown-cmark](https://github.com/pulldown-cmark/pulldown-cmark).
The web pages use no third-party code and no web fonts. The wordmark is set in
[Montserrat](https://github.com/JulietaUla/Montserrat) (SIL OFL), outlined.

The Python package began in 2022 as
[siamese-optimizer](https://pypi.org/project/siamese-optimizer/), which simulated lines on SimPy.
Its ideas for designing a line went into SimuLancer itself, in the
[V-graph](methods/v-graph.md) and the search for the [best values](run/best-values.md).

## Contributing

[`CONTRIBUTING.md`](https://github.com/castle-suite/SimuLancer/blob/main/CONTRIBUTING.md) has the details: tests, pull requests and where decisions are recorded. [Architecture](architecture.md) is the map of the code, and the [format specification](format.md) the reference for the files.

Build and test with Cargo:

```sh
cargo test --workspace
cargo run --release -- run examples/conveyor-line.yaml
tests/ui/run.sh                # browser tests: the animation's replay, then the web pages (needs Firefox)
```

CI also runs `cargo fmt --all --check` and `cargo clippy --workspace --all-targets`, and
validates every example model: run fmt and clippy before opening a pull request.

Every example's results are pinned in `tests/pinned/`, and `cargo test` fails if a number
moves. If your change is meant to move results, regenerate them and say so in the pull
request:

```sh
UPDATE_PINNED=1 cargo test -p simulancer --test pinned
```
See [CONTRIBUTING.md](https://github.com/castle-suite/SimuLancer/blob/main/CONTRIBUTING.md) for
how changes are made and where a new feature goes in the web pages.

This site is built with [MkDocs Material](https://squidfunk.github.io/mkdocs-material/). To
preview it locally:

```sh
pip install -r requirements-docs.txt
mkdocs serve
```

The screenshots are retaken by `tests/ui/docs-screenshots.sh`. The site publishes to GitHub
Pages on every push to `main` that touches the docs.
