# Source Provenance

This standalone repository was extracted from the Loom subtree of the Neuro
parent repository (`https://github.com/aiaimimi0920/Neuro`) without rewriting
Loom runtime behavior.

## Extraction Lineage

- Parent repository: https://github.com/aiaimimi0920/Neuro
- Verified extraction baseline commit: `8e27b864aa66f289728dcdbc61790a50d401e5b8`
- Standalone import closure commit: `be4bbb7b93a2fdc6723af01d066d84824312d76c`
- Standalone repository design commit: `96c38f7119b2ea67b71edc124c19fea6c3c13584`
- Standalone migration plan commit: `0601ce9899b4332e8c434ff02d067a9d46a3729b`

Generated Cargo, npm, frontend, and Tauri build caches, local credentials, and
unrelated parent-worktree files were excluded from the standalone import. All
current build, test, and release workflows execute directly from this repository
root (`https://github.com/aiaimimi0920/Loom`).
