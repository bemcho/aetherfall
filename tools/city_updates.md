# City updates

The city installer can reconstruct a new release from a previous installation
and a small ZIP. The game reads the resulting complete city as usual.
Keep the old city available until the new one passes verification.

## Prepare an update

Use the sealed release that players received as the source, including its
original player files. Put the new sealed release in a separate directory.
The release machine needs Python 3.11 or newer. Players need no Python.

```sh
python3 -B tools/make_city_update.py "$OLD_CITY" "$NEW_CITY" "$OUT"
```

The inputs are release roots such as `release-2c4e6706-r21`, each containing
`city`, `gardens`, `greenhouse`, `walk` and `SEAL.json`. The output directory
must be outside the inputs. The command verifies both releases, writes one
ZIP and prints a row for `tools/city_updates.txt`. The ZIP contains the
target's four complete checksum lists and seal, plus only payloads whose
path or SHA-256 changed. A removed file needs no marker. No payload that
is absent from the new lists is copied forward.

## Verify and publish

1. Add the row to a test checkout. For a release that has its own full ZIP,
   keep `tools/city_archive.txt` as the independent download for first installs
   and recovery. To publish only an update, use the base archive below.
2. With the previous release installed in a private data directory, run
   `sh tools/install_city.sh "$UPDATE_ZIP"`. For Windows, run
   `powershell -ExecutionPolicy Bypass -File tools\install_city.ps1 "$UPDATE_ZIP"`.
   Compare every output file, including the seal, with the new release and
   confirm no extra files or shared links were created. Repeat on a damaged
   base and check the full installer can recover. Run
   `python3 -B -m unittest discover -s tools -p 'test_install*.py'` and
   `python3 -B -m unittest discover -s tools -p test_make_city_update.py`.
3. With authorization, attach the ZIP and its own SHA-256 file to the
   **target** city's GitHub release. Leave the existing full archive and
   checksums unchanged. Verify the public download before publishing the
   matching installer row. The name in the list and the release must agree.

For R21 to R22, 714 files travel and 1,811 come from the old installation.
The update is 265,399,109 bytes. Both paths produce the same 8,411,567,991
bytes. This saves transfer time. The old and new cities still use separate
storage so either can be removed independently.

## Publishing only the changes

Keep the earlier full ZIP and all its pieces online. Retain their original
names, sizes and checksums in `tools/city_archive.txt`. Add two lines
identifying that full release, for example

```text
base-release release-2c4e6706-r22
base-unpacked-bytes 8411567991
```

Set `unpacked-bytes` to the new city's exact size. Add the matching
base-to-target row to `tools/city_updates.txt` and publish its ZIP and
checksum on the new city's release. A new player needs the update and the
earlier full archive. The installer uses a private copy of that archive
to supply the unchanged files. The only city it installs is the target.

Test a fresh install and one that already has the base. For a manual test
with two local ZIPs, use `sh tools/install_city.sh UPDATE.zip --base-archive BASE.zip`
or `powershell -ExecutionPolicy Bypass -File tools\install_city.ps1 -Archive UPDATE.zip -BaseArchive BASE.zip`.
Use the original download filenames. Confirm that damage to an installed base
can be recovered from the archive without touching the old installation.
