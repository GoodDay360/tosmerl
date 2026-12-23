<div align="center">
  <img src="frontend/public/icons/icon-192.png" width="96" alt="TosMerl logo" />

  <h1>TosMerl</h1>

  <p><strong>Your self-hosted home for movies, TV shows and anime.</strong></p>

  <p>Browse a beautiful catalog powered by Simkl, track what you watch,<br />and stream through your favorite providers — all from your own server.</p>

  <p>
    <a href="https://tosmerl.pages.dev"><img src="https://img.shields.io/badge/Live_Demo-tosmerl.pages.dev-cba6f7?style=for-the-badge&labelColor=1e1e2e" alt="Live demo" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-a6e3a1?style=for-the-badge&labelColor=1e1e2e" alt="MIT License" /></a>
    <a href="https://github.com/GoodDay360/tosmerl/pkgs/container/tosmerl"><img src="https://img.shields.io/badge/Docker-ghcr.io-89b4fa?style=for-the-badge&labelColor=1e1e2e&logo=docker&logoColor=89b4fa" alt="Docker image" /></a>
  </p>
</div>

<p align="center">
  <img src="docs/screenshots/home.png" alt="TosMerl home page" width="100%" />
</p>

## Features

- **Movies, TV & anime** — trending shelves, curated catalogs, search, rich title pages, seasons, episodes, cast and ratings.
- **Continue watching** — favorites, custom categories and watch progress stored in PostgreSQL.
- **Flexible playback** — built-in provider embeds, admin-mapped sources and a personal library player, with a provider catalog that updates without rebuilding.
- **Admin dashboard** — manage users, provider defaults, mappings, external ID types and API access from one place.
- **Open API** — read and sync favorites, categories and progress from your own scripts and apps with scoped personal tokens.
- **Self-hosted & private** — Rust backend, solid frontend, PostgreSQL, installable PWA; no video files stored and no posters proxied.

## Screenshots

<p align="center">
  <img src="docs/screenshots/movies.png" alt="Movies catalog" width="49%" />
  <img src="docs/screenshots/tv.png" alt="TV shows catalog" width="49%" />
</p>
<p align="center">
  <img src="docs/screenshots/anime.png" alt="Anime catalog" width="49%" />
  <img src="docs/screenshots/title-detail.png" alt="Title details" width="49%" />
</p>
<p align="center">
  <img src="docs/screenshots/dashboard.png" alt="Personal dashboard" width="49%" />
  <img src="docs/screenshots/docs.png" alt="API documentation" width="49%" />
</p>

## Quick start

### Docker

```bash
docker compose up -d --build
docker compose logs tosmerl
```

Open `http://localhost:8080`. Add `SIMKL_CLIENT_ID=<your-id>` in a local `.env` beside `docker-compose.yml` (or the environment) for catalog data, then sign in with the bootstrap admin login printed by the container and change the password. See [Docker details](docs/ARCHITECTURE.md#docker-all-in-one-stack).

### Native development

**Windows (PowerShell 7)**

```powershell
pwsh -File .\scripts\setup-env.ps1
# edit backend\.env
cd frontend
npm ci
cd ..
pwsh -File .\scripts\dev.ps1
```

**Linux**

```bash
bash scripts/setup-env.sh
# edit backend/.env
(cd frontend && npm ci)
bash scripts/dev.sh
```

The backend starts on `http://127.0.0.1:8080` and Vite on `http://localhost:5173`.

## Documentation

| | |
|---|---|
| **Setup** | [Windows](docs/SETUP-WINDOWS.md) · [Linux](docs/SETUP-LINUX.md) |
| **Configuration** | [Environment reference](docs/ENVIRONMENT.md) |
| **API** | [API guide](docs/API.md) · [OpenAPI 3.1](docs/openapi.yaml) |
| **Under the hood** | [Architecture, providers & deployment](docs/ARCHITECTURE.md) |
| **Project** | [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Live demo](https://tosmerl.pages.dev) |

## License

MIT — see [LICENSE](LICENSE).
