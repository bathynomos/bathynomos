# 0107: Releases are signed in a protected job of CI

Status: accepted (2026-12-30), amends [0060](0060-releases-signed-outside-ci.md) (where a release is signed)

## Context
Record 0060 kept the release keys out of CI: whoever held them downloaded about 5 GB, signed them on a Linux machine and sent them back. It named the other way, a protected job, for the day signing by hand would prove too heavy. The project owner chose that way before the first release, knowing what it risks.

There are two keys. A console accepts only updates signed by the update key, and the firmware of a machine that trusts the boot key starts what it signed. **A stolen update key cannot be replaced on a console**, which takes a new one only from an update signed by the old one.

## Decision
**One job signs, and it alone gets the keys.** The job `sign` of the workflow `release` runs after every scenario has passed, and names the [environment](https://docs.github.com/en/actions/reference/workflows-and-actions/deployments-and-environments) `release` of GitHub, whose secrets are the two private keys, the certificate and the passphrase. GitHub gives them to no other job, and to this one only under the rules of the environment:

- The project owner approves the job each time, from a browser or GitHub's application.
- Only `main` may use the environment: not a pull request, the merge queue, another branch or a tag.
- Administrators cannot pass over these rules.

The workflow reads these settings before it builds a release, and stops if they are not so. A secret of the repository or of the organization would reach every workflow, so none holds a key.

**The job runs as little as it can,** since anything that runs in it could take the keys:

- Three actions of GitHub, named by their commits: checkout, and the transfer of artifacts.
- The container of Arch Linux that the other jobs use, named by its hash, and the packages of the pinned snapshot, whose signatures pacman checks. The Rust compiler is one of them, so nothing comes from rustup.
- `bathynomos-release`, a crate of its own compiled in the job, with the 30 crates that `Cargo.lock` names by their hashes. `cargo xtask`, which signed until now, brings more than 220.

It restores no cache, which every job of `main` can write and which can replace any file of the machine. It takes from other jobs the files to sign, and no program. Its token only reads the repository. The keys are written to memory alone, and the runner is destroyed afterwards.

**Another job writes the draft,** without the keys. The project owner publishes it: nothing reaches a console before.

**The rehearsal runs the same action,** `sign-release`, in the same container, with keys and a passphrase made for the run. Only the environment and its secrets are not rehearsed.

What 0060 decides on the build, the names of the files and their signatures does not change.

## What risk is left
- **Whoever can change `main` can take the keys** with a change of this job, once the project owner approves a run that holds it. Signed outside CI, the same person could have one bad system signed, not take the key.
- **Whoever acts as the project owner on GitHub can approve,** or change the rules: with a stolen session, or a token or an application that has the right. Two-factor authentication protects the first. Agents that work on the project never approve this job ([AGENTS.md](../../AGENTS.md)).
- **GitHub, Arch Linux, and the authors of these actions and crates** are trusted with the keys. So are the tools that open the files to sign (zstd, mtools, erofs-utils, cryptsetup, systemd): a build taken over by one of its many parts could attack them with a file made for it.
- **After a theft,** the consoles already installed accept the thief's updates, if these reach them: from the release page of the project, or a USB drive. Publishing another key repairs only new installations.

The passphrase beside the keys protects nothing on GitHub. It is there so that the project owner uploads the keys as they are, without a copy in clear.

## Alternatives rejected
- **Signing outside CI,** as 0060 decided: the keys are safer there. It asks for a Linux machine and a download of 5 GB at each release, which the project owner does not want.
- **A key kept by a signing service** that never shows it: the workflow could only ask for signatures, and the access could be withdrawn. It costs money and an account. It remains the best repair of the first risk above.
- **One job for each key:** the firmware's signature is inside the medium, whose hash the other key signs, so two jobs would run, one after the other, with the same tools and two approvals.
- **A program compiled in another job:** every job of a run can write artifacts, and the crates compiled there would be in the program all the same.

## Consequences
- The files to sign are kept for 31 days: GitHub refuses by itself a job that waits longer than 30 for its approval. Until it is approved or rejected, no other run of `release` starts on `main`.
- A wrong secret stops the job before it signs anything. Once it is corrected, "Re-run failed jobs" signs the same files, after another approval.
- The project owner keeps a copy of the keys offline: GitHub never shows a secret again.
- The check of the environment's settings, and the job in it, run for the first time with the first release (unverified).

## What would change it
A signing service within the project's means, a second maintainer who can approve what the first starts, or a sign that a key has leaked.
