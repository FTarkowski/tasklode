# Contributing

Thanks for your interest in Tasklode. The project is in early development and is maintained by its owner, who decides on its direction.

## How to help

- **Report a bug** — open an issue using the *Bug report* template.
- **Suggest a feature** — open an issue using the *Feature request* template and describe the problem first, then the idea.
- **Security issue** — do **not** open a public issue. See [SECURITY.md](SECURITY.md).

## Pull requests

- Please **open an issue first** and wait for agreement before writing code. Unsolicited pull requests may be closed without review.
- Pull requests are reviewed and merged only by the maintainer.
- Keep changes small and focused; one logical change per pull request.
- Run the [CI checks](.github/workflows/ci.yml) locally before opening a pull request.

## Automated checks

CodeQL scans Rust, JavaScript, TypeScript and GitHub Actions. CI checks Rust dependencies for security advisories, licenses, duplicate versions and sources. Run `cargo deny --all-features --locked check` to apply the same [rules](deny.toml) locally.

## Local Rust coverage (optional)

With [cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov) and the Rust `llvm-tools-preview` component installed, run `cargo llvm-cov --workspace --html` from the repository root. Open `target/llvm-cov/html/index.html` to view the report. CI does not require coverage.

## License

By contributing you agree that your contribution is licensed under the [MIT License](LICENSE).
