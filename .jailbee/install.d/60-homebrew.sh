#!/bin/bash
# 60-homebrew — install Homebrew (Linuxbrew) as the dev user, to test the
# formula of `release.sh formula`.
# Env: CONTAINER_USER, JAILBEE_USER_HOME
# Installs: /home/linuxbrew/.linuxbrew (brew is in its bin/, and on PATH
# through the dev user's ~/.profile)
#
# Homebrew's default prefix on Linux is /home/linuxbrew/.linuxbrew; its
# bottles are built for it. Root only makes the directory and hands it to
# the dev user: Homebrew refuses to run as root. The installer script is
# pinned by commit and checked by checksum, so that what runs is the file
# that was read. Homebrew itself is whatever it is at the build; tests set
# HOMEBREW_NO_AUTO_UPDATE=1, so it stays so until the image is rebuilt.
# To update: raise `commit`, read the script, and put in its new checksum.
set -euo pipefail

commit=1ab2a262b99a9ad41ad610719358647902ede66a
sha256=1a3e980f037257256f665a6dd3a67091d6f760e62459ea73c1bbd2e454c6530b
script=/tmp/homebrew-install.sh
prefix=/home/linuxbrew/.linuxbrew

echo "==> Installing Homebrew prerequisites"
apt-get update -qq
apt-get install -y --no-install-recommends build-essential procps curl file git

echo "==> Making ${prefix} for ${CONTAINER_USER}"
mkdir -p "$prefix"
chown -R "${CONTAINER_USER}:" /home/linuxbrew

echo "==> Installing Homebrew as ${CONTAINER_USER}"
curl -fsSL -o "$script" \
    "https://raw.githubusercontent.com/Homebrew/install/${commit}/install.sh"
echo "${sha256}  ${script}" | sha256sum -c -
chmod 644 "$script"
runuser -l "${CONTAINER_USER}" -c "NONINTERACTIVE=1 /bin/bash $script"
rm "$script"

# brew on the dev user's PATH in login shells; the tests do not need more.
runuser -l "${CONTAINER_USER}" -c \
    "echo 'eval \"\$(${prefix}/bin/brew shellenv)\"' >> ${JAILBEE_USER_HOME}/.profile"

test -x "${prefix}/bin/brew"
