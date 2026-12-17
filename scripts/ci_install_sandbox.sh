#!/usr/bin/env bash
# For CI's runners: install bubblewrap and socat, and let unprivileged programs make user namespaces, which bubblewrap
# needs (Ubuntu 24.04 forbids it by default).
#
# A runner's package sources include mirrors besides Ubuntu's, such as packages.microsoft.com. One of them refusing
# requests for a few minutes made `apt-get update` fail jobs that need nothing from it. The update is tried three
# times; if it still fails, the install goes ahead with the lists that were read, and fails by itself when Ubuntu's are
# among the missing.
set -euo pipefail
for try in 1 2 3; do
  if sudo apt-get update -q; then break; fi
  echo "::warning::apt-get update failed (try $try of 3)"
  if [ "$try" -lt 3 ]; then sleep 20; fi
done
sudo apt-get install -y -q bubblewrap socat
if [ -e /proc/sys/kernel/apparmor_restrict_unprivileged_userns ]; then
  sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0
fi
