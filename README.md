<div align="center">
  <img src="frontend/public/icons/icon-192.png" width="96" alt="TosMerl logo" />

  <h1>TosMerl</h1>

  <p><strong>Self-hosted web app for movies, TV shows and anime.</strong></p>

  <p>TosMerl loads catalog data from Simkl, stores favorites and watch progress in PostgreSQL,<br />and plays titles through embed providers configured on your server.</p>

  <p>
    <a href="https://tosmerl.pages.dev"><img src="https://img.shields.io/badge/Live_Demo-tosmerl.pages.dev-cba6f7?style=for-the-badge&labelColor=1e1e2e" alt="Live demo" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-a6e3a1?style=for-the-badge&labelColor=1e1e2e" alt="MIT License" /></a>
    <a href="https://github.com/GoodDay360/tosmerl/pkgs/container/tosmerl"><img src="https://img.shields.io/badge/Docker-ghcr.io-89b4fa?style=for-the-badge&labelColor=1e1e2e&logo=docker&logoColor=89b4fa" alt="Docker image" /></a>
  </p>
</div>

<p align="center">
  <img src="docs/screenshots/home.png" alt="TosMerl home page" width="100%" />
</p>

## Overview

TosMerl is a web application you host yourself. It reads catalog metadata from Simkl, keeps user data in PostgreSQL, and opens embed providers for playback. It does not host video files or proxy posters.

- Movie, TV and anime catalogs with search, trending lists, title pages, seasons and episodes.
- Favorites, custom categories and watch progress saved in PostgreSQL.
- Admin dashboard for users, providers, provider defaults, mappings, external ID types and API access.
- External API for reading and syncing favorites, categories and progress with personal tokens.
- Docker image, native setup guides for Windows and Linux, and an installable PWA frontend.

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

Open `http://localhost:8080`. Add `SIMKL_CLIENT_ID=<your-id>` to a local `.env` file next to `docker-compose.yml` or to the environment to load catalog data. The container prints the first admin login when it starts. Change that password after signing in. See [Docker setup](docs/ARCHITECTURE.md#docker-all-in-one-stack) for overrides and image details.

### Native development

Windows with PowerShell 7:

```powershell
pwsh -File .\scripts\setup-env.ps1
# edit backend\.env
cd frontend
npm ci
cd ..
pwsh -File .\scripts\dev.ps1
```

Linux:

```bash
bash scripts/setup-env.sh
# edit backend/.env
(cd frontend && npm ci)
bash scripts/dev.sh
```

The backend listens on `http://127.0.0.1:8080` and Vite runs on `http://localhost:5173`.

## Documentation

- [Windows setup](docs/SETUP-WINDOWS.md) and [Linux setup](docs/SETUP-LINUX.md)
- [Environment reference](docs/ENVIRONMENT.md)
- [API guide](docs/API.md) and [OpenAPI 3.1 specification](docs/openapi.yaml)
- [Architecture, providers and deployment](docs/ARCHITECTURE.md)
- [Contributing](CONTRIBUTING.md), [security policy](SECURITY.md) and [live demo](https://tosmerl.pages.dev)

## License

MIT. See [LICENSE](LICENSE).
