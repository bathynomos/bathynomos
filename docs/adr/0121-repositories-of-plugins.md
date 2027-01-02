# 0121: Plugins also come from repositories that the player adds

Status: accepted (2027-01-02), built. Completes [0117](0117-plugins-of-the-preparation-tool.md).

## Context
A plugin of the preparation tool is a file that the player adds by hand ([0117](0117-plugins-of-the-preparation-tool.md)). Each correction of its author is one more file to fetch and to add, for each plugin, and nothing says that there is one. Many authors also keep their plugins in a private repository.

## Decision
- **The player adds the address of a repository once**, in the settings of the app, in developer mode. The app lists its plugins, and the player installs those they want. Adding a file by hand stays: it needs no connection.
- **A repository is a list beside its archives** ([`plugins.toml`](../../protocols/plugin-index.md)), as for recipes ([0041](0041-recipes.md)): a folder on the web, or a release of a GitHub repository under a fixed tag. Nothing runs on the side of the author.
- **Updates come by themselves when the app opens**, unless the player turns that off for a repository. Only plugins installed from that repository are updated, when the digest of their archive changes. What the player gave to a plugin stays. An update waits for the games that are being prepared, and the next ones for it.
- **An archive is installed only if its size, its digest and its id are those of the list.** As with a file, a plugin has the rights of the player, and the app says so: trust in a repository is trust in its author.
- **A private repository is read with a key of the player**, which GitHub makes for this use: it can read and nothing else. The app opens that page with all its choices made but one, which repository the key opens: GitHub lets no address choose it, so the app tells the player. The key is kept by the system, with the passwords of the player (Credential Manager, Keychain, Secret Service), never in the settings of the app nor in its logs. It goes to GitHub only, and not to the storage that GitHub sends to.
- **Removing a repository removes its key, and keeps its plugins**, which are then as if they were added by hand.
- BathynomOS has no repository, and names none.

## Consequences
- With a repository, opening the app asks it for its list. With updates turned off for it, nothing is installed then. Without one, or outside developer mode, the app asks nothing of anyone.
- A Linux desktop without a Secret Service cannot add a private repository. Those of the Steam Deck, GNOME and KDE have one.
- An author whose archives differ at each build gives an update each time.

## Alternatives rejected
- **The catalogues of recipes**: a recipe installs programs on the console. Plugins are for another machine and other systems, and have no revision or offer to check.
- **Signing in to GitHub from the app**: it needs an application registered with GitHub by the project, and asks for more than reading one repository.
- **The source code of the repository as the plugins**: most of them have programs to build, and a player has no compiler.
- **Comparing versions**: 0117 never compares them, and a correction whose number was forgotten would not come.
