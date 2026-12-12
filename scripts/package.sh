#!/usr/bin/env bash
# Run after cargo build --release --locked --workspace on the destination platform.
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
version=$(<VERSION)
host=$(rustc -vV | awk '/^host:/ {print $2}')
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && $host =~ ^[a-zA-Z0-9_-]+$ ]] || exit 2
suffix=''
case "$host" in *-windows-*) suffix=.exe ;; esac
name="chaldea-$version-$host"
mkdir -p target/dist
stage=$(mktemp -d target/dist/.build.XXXXXXXX)
trap 'rm -rf -- "$stage"' EXIT
mkdir -p "$stage/$name/bin" "$stage/test project"
"target/release/chaldea-verify$suffix" --package-files > "$stage/inputs"
while IFS= read -r path; do
    mkdir -p "$stage/$name/$(dirname -- "$path")"
    cp -P "$path" "$stage/$name/$path"
    [[ -f "$stage/$name/$path" && ! -L "$stage/$name/$path" ]]
done < "$stage/inputs"
chmod +x "$stage/$name/install.sh"
for binary in chaldea-install chaldea-runtime; do
    [[ -f "target/release/$binary$suffix" && ! -L "target/release/$binary$suffix" ]]
done
cp "target/release/chaldea-install$suffix" "$stage/$name/bin/"
cp "target/release/chaldea-runtime$suffix" "$stage/"
(
    cd "$stage"
    tar -czf "$name.tar.gz" "$name"
    tar -czf "runtime-$version-$host.tar.gz" "chaldea-runtime$suffix"
    { cat inputs; echo "bin/chaldea-install$suffix"; } | sort > expected
    tar -tzf "$name.tar.gz" | sed -e '/\/$/d' -e "s|^$name/||" | sort > actual
    diff -u expected actual
    mkdir unpack
    tar -xzf "$name.tar.gz" -C unpack
    tar -xzf "runtime-$version-$host.tar.gz" -C unpack
    "unpack/chaldea-runtime$suffix" --help >/dev/null
    launcher="unpack/$name/install.sh"
    [[ $(bash "$launcher" --version) == "Chaldea $version" ]]
    args=(--project "$PWD/test project" --target agents --skills-dir "$PWD/local skills")
    if bash "$launcher" "${args[@]}" --check; then exit 1; else [[ $? == 1 ]]; fi
    bash "$launcher" "${args[@]}"
    bash "$launcher" "${args[@]}" --check
    for archive in *.tar.gz; do
        if command -v sha256sum >/dev/null; then
            sha256sum "$archive" > "$archive.sha256"
        else
            shasum -a 256 "$archive" > "$archive.sha256"
        fi
    done
)
mv "$stage"/*.tar.gz "$stage"/*.sha256 target/dist/
