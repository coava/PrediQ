# Self-hosted practice apps

Open-source web apps run locally in Docker, so tasks can be mined, perturbed and
published without touching other people's sites (learning note 10). Each folder
has a `compose.yaml` and a `setup.ps1` that starts and seeds the app. Passwords
are generated into a gitignored `.env` in the app folder.

| App | URL | Content | Mine with |
|---|---|---|---|
| `woocommerce` | http://localhost:8081 | WooCommerce sample shop: 18 products, categories, cart, account | `exp9-record-sitemap.ps1 -Site woo` |
| `discourse` | http://localhost:8082 | 5 categories, 25 synthetic topics with replies (plus Discourse's default topics) | `exp9-record-sitemap.ps1 -Site forum` |
| `gitea` | http://localhost:8083 | Gitea code hosting: 6 users, an organization, 6 repositories, 22 issues with labels, milestones and comments. Held out: evaluation only | `exp9-record-sitemap.ps1 -Site gitea` |
| `mediawiki` | http://localhost:8084 | MediaWiki for a hiking club: 12 articles with a template, tables, a talk page, categories and a revision history by 5 editors. Held out: evaluation only | `exp9-record-sitemap.ps1 -Site wiki` |

Stop an app with `docker compose down` in its folder; add `-v` to delete its data.
Licenses: WordPress and WooCommerce are GPL-2.0+, Discourse is GPL-2.0, Gitea is MIT, MediaWiki is GPL-2.0+.
The seeded forum, Gitea and wiki content was written for PrediQ.
