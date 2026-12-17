# Shared Nix publishing

Publish this repository publicly and tag the reviewed workflow `v1` before enabling callers. GitHub resolves `mlavrinenko/.github/.github/workflows/nix-cache.yml@v1` as owner, repository, workflow path, ref. Protect the tag and review any updates: this workflow receives a write secret. Pin callers to a commit for immutable releases.

Each caller stores its own revocable **mlavrinenko cache write token** as `CACHIX_AUTH_TOKEN` in Actions secrets. Never pass a personal account token. Use a workflow with read-only contents permission, triggered by pushes to `main` or manual dispatch on `main`:

```yaml
jobs:
  publish:
    uses: mlavrinenko/.github/.github/workflows/nix-cache.yml@v1
    with:
      packages: default full  # omit the with block for default alone
    secrets:
      CACHIX_AUTH_TOKEN: ${{ secrets.CACHIX_AUTH_TOKEN }}
```

The hosted Linux runner checks out the **caller**, reads the public cache, and pushes only the named package outputs and their runtime closures. No dev shell or build intermediates. Each repository with write access is trusted by every cache consumer. Keep PR checks separate and read-only.

Consumers run `cachix use mlavrinenko` once and use the application's own flake without overriding its build inputs. After a successful run, check the exact revision with `nix path-info --store https://mlavrinenko.cachix.org /nix/store/...` using the output path from `nix eval --raw .#packages.x86_64-linux.default.outPath` in that checkout.

Without a token the build runs but uploads are skipped. After setting the secret, dispatch the caller’s Nix cache workflow on main.
