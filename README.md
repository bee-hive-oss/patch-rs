# patch-rs

A faithful Rust port of [GNU patch](https://www.gnu.org/software/patch/) 2.8.1.
The program is meant to match GNU patch: the same messages, exit codes, and
files written. It does not add features beyond that port.

Build and run:

```sh
cargo build
./target/debug/patch --help
```

The GNU patch 2.8.1 test scripts live in `tests/gnu_patch_testsuite/` (see
`ORIGIN.md`). Score this binary with:

```sh
cargo build
tests/run_gnu_testsuite.sh
```

The script prints `passed/total`. A test that fails to start counts as a
failure in that total.

## Starter cases

The starter-case harness runs GNU patch and patch-rs on the same files, then compares the exit code, stdout, stderr, and every file byte for byte. Cases live in `tests/cases/` and the runner is `tests/diff_harness.py`.

```sh
python3 tests/diff_harness.py --ref /usr/local/bin/patch --cand "$PWD/target/release/patch"
```

It prints `SCOREBOARD: passed / total`.

## License

GNU General Public License, version 3 or later. See `LICENSE`.

## Credits

Bee, Grok Bot, and Nori.
