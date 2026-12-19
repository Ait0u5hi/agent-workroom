#!/bin/sh
# Install Workroom for this user: the programs `workroom` and `workroom-fence`, side by side, in ~/.local/bin.
#
#   curl -fsSL https://raw.githubusercontent.com/BitmancyLabs/agent-workroom/main/scripts/install.sh | sh
#   curl -fsSL https://raw.githubusercontent.com/BitmancyLabs/agent-workroom/main/scripts/install.sh | sh -s -- --help
#
# It takes the newest release's archive for this machine, checks it against the release's SHA256SUMS, and puts the
# two programs in place. When there is no release yet, or with --from-source, it builds them from the source instead,
# which needs Rust. It never runs sudo and changes no system setting: what needs root (bubblewrap, socat, git, a C
# compiler) it names, with the command for this Linux, for you to run. It edits no shell file: when the folder is not
# on PATH it prints the line to add. Run it again to update; your data and settings are not touched.
set -eu

REPO_URL=${WORKROOM_REPO_URL:-https://github.com/BitmancyLabs/agent-workroom}
RELEASES=${WORKROOM_RELEASES_URL:-$REPO_URL/releases}
DIR=${WORKROOM_INSTALL_DIR:-${XDG_BIN_HOME:-${HOME:-}/.local/bin}}
VERSION=${WORKROOM_VERSION:-}
REF=main
MODE=auto
ARCHIVE=
SUMS=
DRY=
UNINSTALL=
SERVICE=

say() { printf '%s\n' "$*"; }
warn() { printf 'install: %s\n' "$*" >&2; }
die() { printf 'install: %s\n' "$*" >&2; exit 1; }
# Run a command, or only show it with --dry-run.
run() { if [ -n "$DRY" ]; then say "  would run: $*"; else "$@"; fi; }

usage() {
	cat <<'EOF'
Install Workroom for this user, without sudo.

usage: install.sh [options]

  --dir DIR           where the programs go (default ~/.local/bin; also WORKROOM_INSTALL_DIR)
  --version X.Y.Z     that release, not the newest (also WORKROOM_VERSION)
  --from-source       build from the source with Rust, even when there is a release. Run from a clone, it builds
                      that clone; otherwise it clones the repository into ~/.cache/workroom/source
  --ref REF           with --from-source and no clone: the branch or tag to build (default main)
  --archive FILE      install from an archive already here (as `make dist` makes); with --sha256sums, checked first
  --sha256sums FILE   the SHA256SUMS file to check --archive against
  --service           afterwards, run Workroom as a systemd user service (workroom service install)
  --dry-run           say what would be done, and do nothing
  --uninstall         take the two programs out of the folder (and the service, if there is one); keeps your data
  -h, --help          this text

Environment: WORKROOM_INSTALL_DIR, WORKROOM_VERSION, WORKROOM_RELEASES_URL (a mirror of the releases page).
EOF
}

while [ $# -gt 0 ]; do
	case $1 in
	--dir) [ $# -ge 2 ] || die "--dir needs a folder"; DIR=$2; shift ;;
	--version) [ $# -ge 2 ] || die "--version needs a version, such as 0.1.0"; VERSION=${2#v}; shift ;;
	--from-source) MODE=source ;;
	--ref) [ $# -ge 2 ] || die "--ref needs a branch or tag"; REF=$2; shift
		case $REF in -* | "") die "--ref takes a branch or tag name, not $REF" ;; esac ;;
	--archive) [ $# -ge 2 ] || die "--archive needs a file"; ARCHIVE=$2; MODE=archive; shift ;;
	--sha256sums) [ $# -ge 2 ] || die "--sha256sums needs a file"; SUMS=$2; shift ;;
	--service) SERVICE=1 ;;
	--dry-run) DRY=1 ;;
	--uninstall) UNINSTALL=1 ;;
	-h | --help) usage; exit 0 ;;
	*) usage >&2; die "unknown option: $1" ;;
	esac
	shift
done

[ -n "$DIR" ] || die "no folder to install to: HOME is not set; give --dir DIR"
case $DIR in /*) ;; *) die "--dir must be an absolute path: $DIR" ;; esac

# The command that installs packages on this Linux, read from /etc/os-release, as `workroom doctor` reads it.
package_tool() {
	# shellcheck disable=SC1091
	ids=$( (. /etc/os-release 2>/dev/null && printf '%s %s' "${ID:-}" "${ID_LIKE:-}") || true)
	for id in $ids; do
		case $id in
		debian | ubuntu) say "sudo apt-get install"; return ;;
		fedora | rhel | centos) say "sudo dnf install"; return ;;
		arch) say "sudo pacman -S"; return ;;
		suse | opensuse) say "sudo zypper install"; return ;;
		alpine) say "sudo apk add"; return ;;
		esac
	done
	say "install with your package manager:"
}

# --uninstall: the programs, and the service if this user has one. The data folder and the settings stay.
if [ -n "$UNINSTALL" ]; then
	if [ -x "$DIR/workroom" ] && [ -f "${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/workroom.service" ]; then
		run "$DIR/workroom" service uninstall || warn "the service could not be taken out; see: $DIR/workroom service status"
	fi
	for p in workroom workroom-fence; do
		if [ -e "$DIR/$p" ]; then run rm -f "$DIR/$p"; say "removed $DIR/$p"; fi
	done
	say "Your data and settings are kept. To remove them too:"
	say "  rm -rf ${XDG_DATA_HOME:-~/.local/share}/workroom ${XDG_CONFIG_HOME:-~/.config}/workroom"
	exit 0
fi

# This machine: Linux on x86-64 or ARM64, the two the releases are built for.
[ "$(uname -s)" = Linux ] || die "Workroom runs on Linux only: its sandbox is built on Linux namespaces"
case $(uname -m) in
x86_64 | amd64) ARCH=x86_64 ;;
aarch64 | arm64) ARCH=aarch64 ;;
*) die "no build for $(uname -m): Workroom is built for x86_64 and aarch64" ;;
esac

# What Workroom needs on the machine, which only root can install. It says, and goes on: `workroom doctor` decides.
missing=
for p in bwrap:bubblewrap socat:socat git:git; do
	[ -x "/usr/bin/${p%%:*}" ] || missing="$missing ${p#*:}"
done

# Downloads go over HTTPS only, redirects included, with TLS 1.2 or newer.
fetch() { # URL FILE
	if command -v curl >/dev/null 2>&1; then
		curl --proto '=https' --proto-redir '=https' --tlsv1.2 -fsSL --retry 3 -o "$2" "$1"
	elif command -v wget >/dev/null 2>&1; then
		wget --https-only --secure-protocol=TLSv1_2 -q -O "$2" "$1"
	else
		die "neither curl nor wget is here to download with: $(package_tool) curl"
	fi
}

# Where GitHub's /releases/latest leads: /releases/tag/vX.Y.Z when there is a release, /releases when there is none.
where_latest() {
	if command -v curl >/dev/null 2>&1; then
		curl --proto '=https' --proto-redir '=https' --tlsv1.2 -fsSL -o /dev/null -w '%{url_effective}' "$RELEASES/latest"
	elif command -v wget >/dev/null 2>&1; then
		wget --https-only --secure-protocol=TLSv1_2 -q -S -O /dev/null "$RELEASES/latest" 2>&1 |
			sed -n 's/^ *[Ll]ocation: *//p' | tr -d '\r' | tail -n 1
	else
		die "neither curl nor wget is here to download with: $(package_tool) curl"
	fi
}

# The newest release's version; empty only when the releases page says there is none. Any other answer, or none, stops
# the install: a lookup that failed must not turn into a build of the newest source.
latest_version() {
	url=$(where_latest) || url=
	case $url in
	*/releases/tag/v*) say "${url##*/tag/v}" ;;
	"$RELEASES" | "$RELEASES/") ;;
	*) die "could not find out whether there is a release (asked $RELEASES/latest, got ${url:-no answer}). Try again, pin one with --version X.Y.Z, or build the source on purpose with --from-source" ;;
	esac
}

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT INT TERM

# Check an archive against a SHA256SUMS file, by the archive's own name.
check_sum() { # ARCHIVE SUMS
	command -v sha256sum >/dev/null 2>&1 || die "sha256sum is missing, so the archive cannot be checked: $(package_tool) coreutils"
	name=$(basename "$1")
	line=$(grep "  \**$name\$" "$2" || true)
	[ -n "$line" ] || die "$2 has no line for $name"
	want=${line%% *}
	got=$(sha256sum "$1" | cut -d' ' -f1)
	[ "$want" = "$got" ] || die "$name does not match its SHA256SUMS line (expected $want, got $got): nothing was installed"
	say "  $name matches SHA256SUMS"
}

# A folder only this user can change: owned by them, and not writable by others unless sticky. Programs put where
# someone else can replace them would run as you.
check_dir() {
	[ -d "$DIR" ] || return 0
	[ -O "$DIR" ] || die "$DIR belongs to someone else; install somewhere of your own with --dir"
	if [ -n "$(find "$DIR" -maxdepth 0 \( -perm -0002 -o -perm -0020 \) ! -perm -1000 2>/dev/null)" ]; then
		die "others can write in $DIR, so they could replace the programs; install somewhere of your own with --dir"
	fi
}

# Put the two programs from FOLDER into DIR. Each is copied to a new file of its own beside its place, made here and
# never one already there, and renamed over it, so a running Workroom keeps the program it started with and nothing
# is ever half-written.
put() { # FOLDER
	for p in workroom workroom-fence; do
		[ -n "$DRY" ] || { [ -f "$1/$p" ] && [ ! -L "$1/$p" ]; } || die "$1 has no $p, or it is a link"
	done
	run mkdir -p "$DIR"
	check_dir
	for p in workroom workroom-fence; do
		if [ -n "$DRY" ]; then
			say "  would copy $1/$p to a new file in $DIR, then mv -f it to $DIR/$p"
			continue
		fi
		new=$(mktemp "$DIR/.$p.XXXXXX")
		cp "$1/$p" "$new"
		chmod 755 "$new"
		mv -f "$new" "$DIR/$p"
	done
}

from_archive() { # ARCHIVE
	say "Unpacking $(basename "$1")"
	mkdir -p "$TMP/unpacked"
	tar -xzf "$1" -C "$TMP/unpacked"
	folder=$(find "$TMP/unpacked" -mindepth 1 -maxdepth 2 -type f -name workroom -exec dirname {} \; | head -n 1)
	[ -n "$folder" ] || die "$(basename "$1") holds no workroom program"
	put "$folder"
}

from_release() { # VERSION
	name=workroom-$1-$ARCH-linux.tar.gz
	say "Downloading Workroom $1 for $ARCH from $RELEASES"
	if [ -n "$DRY" ]; then
		say "  would download $RELEASES/download/v$1/$name and SHA256SUMS, check one against the other, and unpack it"
		return
	fi
	fetch "$RELEASES/download/v$1/$name" "$TMP/$name" || die "could not download $name: is there a release $1 for $ARCH?"
	fetch "$RELEASES/download/v$1/SHA256SUMS" "$TMP/SHA256SUMS" || die "could not download SHA256SUMS of release $1"
	check_sum "$TMP/$name" "$TMP/SHA256SUMS"
	from_archive "$TMP/$name"
}

from_source() {
	# Rust through rustup, which fetches the toolchain rust-toolchain.toml names; and a C compiler for the linker.
	if ! command -v cargo >/dev/null 2>&1 && [ -x "$HOME/.cargo/bin/cargo" ]; then PATH=$HOME/.cargo/bin:$PATH; fi
	need=
	command -v cargo >/dev/null 2>&1 || need="$need rust"
	command -v cc >/dev/null 2>&1 || need="$need cc"
	if [ -n "$need" ]; then
		warn "building from source needs what is not here:"
		case $need in *rust*)
			warn "  Rust, through rustup (https://rustup.rs), for this user:"
			warn "    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain none"
			warn "    . \"\$HOME/.cargo/env\"" ;;
		esac
		case $need in *cc*)
			case $(package_tool) in
			"sudo apt-get install") warn "  a C compiler: sudo apt-get install build-essential" ;;
			"sudo dnf install") warn "  a C compiler: sudo dnf install gcc" ;;
			*) warn "  a C compiler (gcc or clang): $(package_tool) gcc" ;;
			esac ;;
		esac
		die "install those, then run this again"
	fi
	# Run as a file from a clone's scripts folder, build that clone; piped into sh, there is no file to go by.
	here=
	case $0 in *scripts/install.sh) here=$(cd "$(dirname "$0")/.." 2>/dev/null && pwd) || here= ;; esac
	if [ -n "$here" ] && [ -f "$here/Cargo.toml" ] && [ -d "$here/crates/workroom" ]; then
		src=$here
		say "Building Workroom from this clone: $src"
	else
		src=${XDG_CACHE_HOME:-$HOME/.cache}/workroom/source
		command -v git >/dev/null 2>&1 || die "git is needed to fetch the source: $(package_tool) git"
		if [ -d "$src/.git" ]; then
			say "Updating the source in $src to $REF"
			run git -C "$src" fetch -q --depth 1 origin -- "$REF"
			run git -C "$src" checkout -q --detach FETCH_HEAD
		else
			say "Fetching the source ($REF) into $src"
			run mkdir -p "$(dirname "$src")"
			run git clone -q --depth 1 --branch "$REF" "$REPO_URL" "$src"
		fi
	fi
	say "Building (the first build takes a few minutes)"
	# From inside the source, where rustup reads rust-toolchain.toml for the version to build with.
	if [ -n "$DRY" ]; then
		say "  would run: cd $src && cargo build --locked --release --workspace"
	else
		(cd "$src" && cargo build --locked --release --workspace)
	fi
	put "$src/target/release"
}

case $MODE in
archive)
	[ -f "$ARCHIVE" ] || die "no such archive: $ARCHIVE"
	[ -n "$SUMS" ] && check_sum "$ARCHIVE" "$SUMS"
	[ -n "$SUMS" ] || warn "no --sha256sums given, so $(basename "$ARCHIVE") is installed unchecked"
	from_archive "$ARCHIVE"
	;;
source) from_source ;;
auto)
	[ -n "$VERSION" ] || VERSION=$(latest_version)
	if [ -n "$VERSION" ]; then
		from_release "$VERSION"
	else
		say "There is no release of Workroom yet, so it is built from the source."
		from_source
	fi
	;;
esac

if [ -n "$DRY" ]; then
	say "Nothing was changed (--dry-run)."
	exit 0
fi

say ""
say "Installed: $("$DIR/workroom" --version) in $DIR"
if [ -n "$missing" ]; then
	say ""
	say "Workroom also needs:$missing. As root, run:"
	say "  $(package_tool)$missing"
fi
case ":${PATH:-}:" in
*":$DIR:"*) cmd=workroom ;;
*)
	cmd=$DIR/workroom
	say ""
	say "$DIR is not on your PATH. Add it, for this shell and the next ones:"
	say "  export PATH=\"$DIR:\$PATH\""
	say "  echo 'export PATH=\"$DIR:\$PATH\"' >> ~/.profile"
	;;
esac
if [ -n "$SERVICE" ]; then
	say ""
	"$DIR/workroom" service install
	exit
fi
say ""
say "Next:"
say "  $cmd setup             checks this machine, shows your settings, and asks you to read \"Before you start\""
say "  $cmd start             serves the page at http://127.0.0.1:7480/ until you press Ctrl-C"
say "  $cmd service install   or keeps it running in the background, also after a restart"
