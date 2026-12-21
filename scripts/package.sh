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
cp "target/release/chaldea-install$suffix" "target/release/chaldea-runtime$suffix" "$stage/$name/bin/"
(
    cd "$stage"
    digest() {
        if command -v sha256sum >/dev/null; then
            sha256sum "$1"
        else
            shasum -a 256 "$1"
        fi
    }
    runtime_hash=$(digest "$name/bin/chaldea-runtime$suffix")
    printf '%s %s\n' "$version" "${runtime_hash%% *}" > "$name/bin/chaldea-runtime.sha256"
    tar -czf "$name.tar.gz" "$name"
    tar -czf "runtime-$version-$host.tar.gz" -C "$name" LICENSE -C bin "chaldea-runtime$suffix"
    { cat inputs; echo "bin/chaldea-install$suffix"; echo "bin/chaldea-runtime$suffix"; echo "bin/chaldea-runtime.sha256"; } | sort > expected
    tar -tzf "$name.tar.gz" | sed -e '/\/$/d' -e "s|^$name/||" | sort > actual
    diff -u expected actual
    mkdir unpack
    tar -xzf "$name.tar.gz" -C unpack
    tar -xzf "runtime-$version-$host.tar.gz" -C unpack
    cmp "unpack/chaldea-runtime$suffix" "unpack/$name/bin/chaldea-runtime$suffix"
    cmp "unpack/LICENSE" "unpack/$name/LICENSE"
    [[ $("unpack/chaldea-runtime$suffix" --version) == "chaldea-runtime $version" ]]
    "unpack/$name/bin/chaldea-runtime$suffix" workflow --help >/dev/null
    launcher="unpack/$name/install.sh"
    [[ $(bash "$launcher" --version) == "Chaldea $version" ]]
    mkdir "local runtime"
    args=(--project "$PWD/test project" --target agents --skills-dir "$PWD/local skills" --runtime-dir "$PWD/local runtime")
    if bash "$launcher" "${args[@]}" --check; then exit 1; else [[ $? == 1 ]]; fi
    bash "$launcher" "${args[@]}"
    bash "$launcher" "${args[@]}" --check
    cmp "unpack/LICENSE" "local skills/chal-run/LICENSE"
    cmp "unpack/LICENSE" "local runtime/chaldea-runtime.LICENSE"
    cmp "unpack/$name/skills/respond/LICENSE" "local skills/chal-respond/LICENSE"
    [[ $("local runtime/chaldea-runtime$suffix" --version) == "chaldea-runtime $version" ]]
    mkdir "shared project"
    (umask 077; mkdir "test profile")
    export HOME="$PWD/test profile"
    if [[ -n "$suffix" ]]; then
        USERPROFILE=$(cygpath -aw "$HOME")
        export USERPROFILE LOCALAPPDATA="$USERPROFILE"
    fi
    private="$PWD/private home"
    global=(install --global --home "$private")
    if bash "$launcher" "${global[@]}" --check; then exit 1; else [[ $? == 1 ]]; fi
    bash "$launcher" "${global[@]}" --yes
    bash "$launcher" "${global[@]}" --check
    cli="$private/bin/chaldea$suffix"
    cmp "unpack/chaldea-runtime$suffix" "$private/engines/$version/chaldea-runtime$suffix"
    [[ $("$cli" --version) == "Chaldea $version" ]]
    shared=(init --project "$PWD/shared project" --use global --pin "$version")
    "$cli" "${shared[@]}" --yes
    "$cli" "${shared[@]}" --check
    "$cli" doctor --project "$PWD/shared project" --json
    bash "$launcher" doctor --project "$PWD/shared project" --json
    [[ ! -e "shared project/.agents/skills" ]]
    cmp "unpack/LICENSE" "$private/packages/$version/portable/chal-run/LICENSE"
    for archive in *.tar.gz; do
        digest "$archive" > "$archive.sha256"
    done
)
mv "$stage"/*.tar.gz "$stage"/*.sha256 target/dist/
