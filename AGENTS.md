Keep main at exactly one root commit. Amend it for each change and push with an explicit lease against the remote revision you started from. If the lease fails, reconcile the remote changes first.
Enable the local push check after cloning with git config --local core.hooksPath .githooks.
