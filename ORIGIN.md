# Origin of `tests/gnu_patch_testsuite`

The files in `tests/gnu_patch_testsuite/` are the `tests/` directory from
GNU patch 2.8.1, copied unchanged (including `Makefile.am`, `Makefile.in`,
`test-lib.sh`, and every test script).

- Upstream: <https://ftp.gnu.org/gnu/patch/patch-2.8.1.tar.gz>
- Released: 23 October 2026 (per the ChangeLog)
- SHA-256: `0f7b43c7ea450c5d3e9eaf8301177628bc0171d580b2bd6a72822409767144ff`
- Signature: `patch-2.8.1.tar.gz.sig` from the same directory
- Verification: GnuPG reported a good signature from Andreas Gruenbacher
  `<agruen@gnu.org>` (RSA key `259B3792B3D6D319212CC4DCD5BF9FEB0313653A`,
  fingerprint `259B 3792 B3D6 D319 212C  C4DC D5BF 9FEB 0313 653A`).
  The key in the GNU keyring (`https://ftp.gnu.org/gnu/gnu-keyring.gpg`)
  is expired; the signature itself verifies.
- The `patch-2.8.1.tar.xz` release (SHA-256
  `3240c7959c5347c8ed347e3c4201c0337bf4240d5cf09d68889e58eeaba30e17`) has an
  identical `tests/` directory.

The suite was moved from the older 2.8 release (`patch-2.8.tar.gz`, released
29 March 2025, SHA-256
`308a4983ff324521b9b21310bfc2398ca861798f02307c79eb99bb0e0d2bf980`) to GNU
patch 2.8.1 in #31.

`tests/run_gnu_testsuite.sh` runs these scripts against this project's
`patch` binary. It does not modify the imported files.
