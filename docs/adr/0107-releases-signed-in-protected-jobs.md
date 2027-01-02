# 0107: Releases are signed in protected jobs of CI

Status: accepted (2026-12-30), amends [0060](0060-releases-signed-outside-ci.md) (where a release is signed); amended 2027-01-02 (nobody approves the jobs, and the workflow publishes)

## Context
Record 0060 kept the release keys out of CI: whoever held them downloaded about 5 GB, signed them on a Linux machine and sent them back. It named the other way, a protected job, for the day signing by hand would prove too heavy. The project owner chose that way before the first release, knowing what it risks.

There are two keys. A console accepts only updates signed by the update key, and the firmware of a machine that trusts the boot key starts what it signed. **A stolen update key cannot be replaced on a console**, which takes a new one only from an update signed by the old one.

## Decision
**Two jobs sign, and each gets one key.** In the workflow `release`, once every scenario has passed:

1. `sign-boot-files` puts the signature of the boot key on what the firmware checks, inside the files, and lists the hashes of the result.
2. `sign-list` signs that list, one small file, with the update key.

Both name the [environment](https://docs.github.com/en/actions/reference/workflows-and-actions/deployments-and-environments) `release` of GitHub, whose secrets are the two private keys, the certificate and the passphrase. GitHub gives them only to a job that names it, and under its rules:

- Only `main` may use the environment: not a pull request, the merge queue, another branch or a tag.
- Administrators cannot pass over this rule.

The workflow reads these settings before it builds a release, and stops if they are not so. A secret of the repository or of the organization would reach every workflow, so none holds a key.

**The jobs run as little as they can,** since anything that runs in one could take its key:

| Job | What runs beside the key |
|---|---|
| both | GitHub's runner, and its actions for the checkout and the artifacts, named by their commits |
| `sign-list` | GnuPG, on one file of a few lines |
| `sign-boot-files` | the container of Arch Linux that the other jobs use, named by its hash; packages of the pinned snapshot, whose signatures pacman checks, the Rust compiler among them; `bathynomos-release`, a crate of its own compiled in the job, with the 30 crates that `Cargo.lock` names by their hashes (`cargo xtask`, which signed until now, brings more than 220) |

They restore no cache, which every job of `main` can write and which can replace any file of the machine. They take from other jobs files to sign, those of the families of machines ([0069](0069-a-family-with-a-kernel-of-its-own.md)) among them since 2027-01-01, and no program; the public key they check these against is that of the repository. Their token only reads the repository. The keys are written to memory alone, and the runner is destroyed afterwards.

**The last jobs publish,** without the keys: the files become the latest release, where consoles look, with the notes that the repository has for the version. Then they check that the files are served there. The tag of the version is made before the build: GitHub refuses to let a workflow [name a commit](https://docs.github.com/en/rest/releases/releases#create-a-release) once a later one of `main` changed the workflows, which happens during a build of two hours.

**Nobody approves a release** (amended 2027-01-02). Until then the project owner approved each of the two jobs and published the draft by hand. They chose to have releases made without them, as those of BathynomOS Paper are, so that a repair reaches consoles without waiting. What stands in the place of their approval:

- The version has its notes in `docs/releases/`, which a pull request brought to `main`, so a release is announced by a change that was reviewed and tested as any other.
- The commit passed the checks that `main` asks of every pull request. The workflow builds nothing without these two.
- Every scenario runs on the files of the release itself, as before.

**A signature cannot be taken back**: anyone with a GitHub account can download the artifacts of a public repository, and once the list is signed, every console accepts the update it is given.

**The rehearsal runs the same two actions,** `sign-boot-files` and `sign-list`, on the same machines, with keys and a passphrase made for the run. Only the environment and its secrets are not rehearsed.

What 0060 decides on the build, the names of the files and their signatures does not change.

## What risk is left
- **Whoever can change `main` can take the keys** with a change of these jobs, or with any other workflow that names the environment. A pull request merges without the review of a second person, so nothing but the review of the project's own agents stands before the keys. Until 2027-01-02 the approval of the project owner stood there too: this is what its removal costs. The split does not help here: a changed job can ask the environment for both keys. Signed outside CI, the same change could have one bad system signed, not take the key.
- **Whoever acts as the project owner on GitHub can start a release,** or change the rules: with a stolen session, or a token or an application that has the right. Two-factor authentication protects the first. Agents that work on the project start releases, and never change the environment ([AGENTS.md](../../AGENTS.md)), which is a rule for them and no barrier.
- **GitHub** is trusted with both keys. Arch Linux and the authors of the crates are with the boot key. So are the tools that open the files to sign (zstd, mtools, erofs-utils, cryptsetup, systemd): a build taken over by one of its many parts could attack them with a file made for it.
- **After a theft of the update key,** the consoles already installed accept the thief's updates, if these reach them: from the release page of the project, or a USB drive. Publishing another key repairs only new installations.

The passphrase beside the keys protects nothing on GitHub. It is there so that the project owner uploads the keys as they are, without a copy in clear.

## Alternatives rejected
- **Signing outside CI,** as 0060 decided: the keys are safer there. It asks for a Linux machine and a transfer of 5 GB each way at each release, which the project owner does not want.
- **A key kept by a signing service** that never shows it: the workflow could only ask for signatures, and the access could be withdrawn. It costs money and an account. It remains the best repair of the first risk above.
- **An environment for each key:** a job changed on `main` can name both, and the settings to make and to keep right would double.
- **One job with both keys:** the update key, which nothing can replace, would be beside every tool that opens the files.
- **A program compiled in another job:** every job of a run can write artifacts, and the crates compiled there would be in the program all the same.

## Consequences
- If the environment asks for an approval again, the workflow waits for it: GitHub refuses by itself a job that waits more than 30 days, and the files to sign are kept 31.
- A wrong secret stops a job before it hands anything over. Once it is corrected, "Re-run failed jobs" signs the same files.
- The project owner keeps a copy of the keys offline: GitHub never shows a secret again.
- The check of the environment's settings, the tag and the jobs that publish are not rehearsed: they run with a release alone. The tag and the jobs that publish are unverified until the first release made this way.

## What would change it
A signing service within the project's means, a second maintainer who can approve what the first starts, players other than the project owner, or a sign that a key has leaked.
