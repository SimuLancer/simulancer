# Deploying SimuLancer

SimuLancer is one program. `simulancer serve` runs the web pages (`/` lists the projects; each opens on `/modeling` to edit its model or `/simulation` to compare scenarios) and their HTTP API, and runs simulations on the same machine. Users only need a browser.

- **There's no database.** One data folder holds `projects/` (one git repository per project) and `runs/` (each run's results, kept across restarts until they're deleted from the Modeling page or their project is deleted), and `accounts.json` when people sign in. A new data folder starts with no projects; people start them blank or from the built-in templates.
- **The only runtime dependency is git**, used to version projects. The Linux binary itself is statically linked. The Docker image includes git.
- **The documentation comes with it.** The help in the web app opens `/docs/` on the same server, served from the `docs` folder next to the binary, so it works on a network without internet and matches the version that runs. Without that folder, `/docs/` redirects to the public site.

## Option 1: binary + systemd

Download `simulancer-<version>-x86_64-linux.tar.gz` from the [releases page](https://github.com/castle-suite/SimuLancer/releases), then:

```sh
tar xzf simulancer-*-x86_64-linux.tar.gz && cd simulancer-*-x86_64-linux
sudo apt install git                     # or your distribution's package
sudo useradd --system --home /var/lib/simulancer --shell /usr/sbin/nologin simulancer
sudo mkdir -p /opt/simulancer && sudo cp -r simulancer docs /opt/simulancer/   # the docs folder next to the binary
sudo ln -sf /opt/simulancer/simulancer /usr/local/bin/simulancer
sudo cp deploy/simulancer.service /etc/systemd/system/
sudo systemctl enable --now simulancer
curl http://127.0.0.1:8080/api/v1/health
```

The service:

- runs as the unprivileged `simulancer` user;
- can only write to `/var/lib/simulancer`;
- listens on `127.0.0.1:8080` only;
- asks people to [sign in](#accounts-and-signing-in): the first account takes the code in `journalctl -u simulancer`.

## Option 2: Docker

```sh
docker run -d --name simulancer --restart unless-stopped \
  -p 127.0.0.1:8080:8080 -v simulancer-data:/data \
  ghcr.io/castle-suite/simulancer:v1.0.0-rc.2
```

- **Image:** about 70 MB: the binary, its documentation and git on Alpine. It runs as an unprivileged user (uid 65532).
- **Signing in:** the first account takes the code in `docker logs simulancer`; see [Accounts](#accounts-and-signing-in).
- **Data:** the projects, the runs and the accounts live in the volume, under `/data`.
- **Host folder instead of a volume:** make it writable by uid 65532 (`sudo chown -R 65532:65532 /srv/simulancer`).
- **Stopping:** `docker stop` shuts down cleanly in well under a second.
- **Building it yourself:** `docker build -t simulancer .`

## Accounts and signing in

A server that other machines can reach (`--host 0.0.0.0`, as in the Docker image) asks people to sign in. One that only listens on this machine, the default, doesn't.

1. **The first account is the administrator's.** Open the page: it asks for a name, a password and a code, which the server prints in its log when it starts (`docker logs simulancer`, or `journalctl -u simulancer`). The code keeps anyone else on the network from making that account first, and stops working once it's made.
2. **The administrator adds the others** on the *Account* page, from the button with a person at the top right. Each new account gets a password, shown once, that its owner can change on the same page.
3. **Anyone with an account makes projects.** Whoever makes one is its owner, and opens it to others.

There are two types of account. A **user** opens the projects they made and the ones others gave them access to. An **administrator** opens every project, and manages the accounts.

### Who opens a project

Its owner decides, account by account, on the projects' page: **⋯ → Who has access…**

| Access to | Lets them |
|---|---|
| **Modeling** | See the model as it's being built, change it, save and publish versions, run it, and edit the documentation |
| **Simulation** | See the published versions, build scenarios and compare them |

- They're independent: someone may have one, the other or both. Either one opens the documentation.
- A project nobody opened to you isn't in your list, and neither are its runs.
- Archiving a project, deleting it and saying who has access stay with its owner and the administrators.
- Projects from before there were accounts, or whose owner's account was removed, have no owner. Only administrators open them, and can pick an owner in the same place.

### When people sign in

`--login` says when people sign in:

- `auto`, the default: when the server listens to other machines, unless `--role-header` lets a proxy say [who's who](#logins-in-the-proxy-instead).
- `always`: also when it only listens on this machine. Use it behind a proxy that adds HTTPS and has no logins of its own.
- `never`: whoever reaches the server can do everything. Only for a network where that's fine, or behind a proxy that asks for a login itself.

Good to know:

- **Use HTTPS** when people sign in over a network: without it, passwords travel in the clear. A reverse proxy adds it (below).
- **A sign-in lasts 30 days** in that browser, also when the server restarts. Changing a password signs out that person's other browsers; an administrator giving a new one, or removing the account, signs out all of them.
- **Wrong passwords:** after five for a name from one address, it waits 30 seconds between tries.
- **An administrator who lost their password** gets a new one on the server, also while it runs: `simulancer reset-password <name> --data /var/lib/simulancer`, or `docker exec simulancer simulancer reset-password <name> --data /data`.
- **Where they are:** `accounts.json` in the data folder, readable only by the server's user, with who has access to each project. It has each password's hash (Argon2id), not the password.
- **Scripts** sign in as a person does and send the cookie back; see the [HTTP API](api.md#signing-in).

## HTTPS and network access

Put the server behind the reverse proxy you already run, and let that handle HTTPS. `deploy/nginx.conf` is a working example; `nginx -t` accepts it. The proxy reaches the server on this machine, so start it with `--login always`, as `deploy/simulancer.service` does: without it, whoever reaches the proxy can do everything.

- **Listening address:** the server listens on `127.0.0.1` by default. Only use `--host 0.0.0.0` when a proxy on another machine must reach it, and firewall the port so nothing else can.
- **Names it answers to:** the server answers requests for its IP address and `localhost`. If people reach it by a name (`https://simulator.example.com`, through a proxy that passes that name on, as `deploy/nginx.conf` does), start it with `--allowed-host simulator.example.com`; repeat the option for more names. Requests for any other name get a `403` that says which option to add. This keeps a page on another website from reaching the server through the browser by pointing a name of its own at it (DNS rebinding).
- **Other websites:** requests that change something are refused when the browser says they come from another site (its `Origin` or `Sec-Fetch-Site` headers), and no other site may show the pages in a frame. Scripts and programs send neither header, so they aren't affected.
- **Sub-paths:** the web interface uses relative URLs, so it can live under a sub-path (`https://intranet/simulator/`).
- **Health checks:** `GET /api/v1/health` returns `200` with the version and queue size, for load balancers and monitoring.

## Logins in the proxy instead

With single sign-on (SSO, LDAP) in your proxy, people don't need another password: after the login, the proxy sets a header with the user's groups, and SimuLancer reads who's who from it.

```sh
simulancer serve --role-header X-Forwarded-Groups --modelers engineering,simulation
```

- **Modelers**, users in one of the `--modelers` groups (`modeler` by default), can do everything.
- **Deciders**, everyone else, see only published projects, all of them. They open the Simulation page, build scenarios, compare them, and run published versions as they are. The Modeling page and every request that changes a model or a project (create, save, publish, archive, delete, run a working copy or changes, delete a run) answer `403`.
- The server then has no accounts of its own, no sign-in page, and no access by project: a group counts everywhere.
- Groups in the header are separated by commas, semicolons or spaces, and compared ignoring case. Most SSO proxies can send them: oauth2-proxy (`X-Forwarded-Groups`), Authelia and Authentik (`Remote-Groups`), Keycloak gatekeepers, or a `map` of `$remote_user` in nginx with basic auth.

**The header must come from the proxy only.** Make the proxy always set it (overwriting whatever the browser sent), and keep the server reachable only through the proxy (the default `--host 127.0.0.1`, or a firewall). Otherwise anyone could claim to be a modeler by sending the header. With nginx and basic auth:

```nginx
map $remote_user $simulancer_groups {
    default  "";
    alice    "engineering";
    bob      "engineering";
}
# in the location block:
proxy_set_header X-Forwarded-Groups $simulancer_groups;
```

## Sizing

| Resource | What drives it |
|---|---|
| CPU | Each run uses **all cores**, one run at a time; other runs wait in a queue. More cores means faster runs. `--threads N` limits a run to N cores, e.g. on a shared host. A run can be cancelled from the Modeling page (or `DELETE /api/v1/runs/{id}`), and the server refuses one bigger than `--max-replications` (10,000 by default) or `--max-simulated-days` per replication (3,650), so a typo can't hold everyone's runs for days. |
| Memory for a run | A run stops with an error when a model holds more than `--max-parts` parts at once (1,000,000 by default), as when parts arrive faster than they leave. That many take some hundreds of MB, times the replications running at once: lower it on a small host. |
| Memory | Small: tens of MB, plus the event log of the run being written. |
| Disk | Each run keeps its results. The event log is the big file, about 7 MB per 128 simulated hours of the conveyor-line example; it's only written for models that ask for one (`outputs.event_log: jsonl`). In Parquet (`event_log: parquet`) it's about a tenth of that. |

For scale: 30 replications of the examples take about 0.2 s on 12 cores.

## Operating it

- **Backups:** back up the `projects` and `scenarios` folders, which hold what people create, and `accounts.json`, if people sign in. Each project is a git repository, so its whole history comes along, and `git clone` works for copies. Run folders can be regenerated, since the same model and seed give identical results.
- **Cleanup:** runs are kept until someone deletes them from the Modeling page; most of their size is the event log behind the animation. Deleting a run's folder by hand while the server is stopped works too: it's gone from the list on the next start.
- **Upgrading:** replace the binary (or pull the new image) and restart. Projects, models and scenarios carry a `format:` version, and the server says clearly if a file needs updating.
- **Logs:** the server logs to stdout/stderr, so `journalctl -u simulancer` or `docker logs simulancer`.

## Programs and scripts

Everything the web interface does goes through the HTTP API. See [HTTP API](api.md), including a Python example.
