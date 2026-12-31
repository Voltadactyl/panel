# API

Admins can add API keys under **Settings**, **API keys**, so that other programs can manage services and nodes. Keys can't be used for accounts, panel settings or the shell.

```bash
curl https://panel.example.com/api/services -H "Authorization: Bearer volta_..."
```

| Request | What it does |
| --- | --- |
| `GET /api/services` | Lists services with their status |
| `GET /api/services/{id}` | Shows one, including its passwords |
| `POST /api/services` | Adds one, such as `{"name": "cache", "template": "valkey", "memory_mb": 256}` |
| `POST /api/services/{id}/start` | Also `stop`, `restart`, `suspend`, `unsuspend`, `reinstall` and `deploy` |
| `POST /api/services/{id}/deploys/{deploy}` | Goes back to an earlier version. The service's `deploys` lists them. |
| `PUT /api/services/{id}/compose` | Changes its Compose file and runs it, such as `{"compose": "services: ...", "main": "web"}` |
| `POST /api/services/{id}/command` | Sends a command to a game server, such as `{"command": "list"}` |
| `PUT /api/services/{id}/address` | Sets the name of a game server, such as `{"address": "smp.example.com"}`. `GET` shows its DNS records. |
| `GET /api/services/{id}/usage?range=day` | Shows what it used in the last `hour`, `day`, `week` or `month` |
| `GET /api/services/{id}/files?path=/data` | Lists a folder. `DELETE` deletes a file or folder. |
| `POST /api/services/{id}/files/zip` | Zips `{"folder": "/data", "names": ["world"], "name": "world.zip"}`. `/unzip` takes `path` and `to`, and `/fetch` takes `url` and `folder`. They go on in the background: `GET .../files/task` says how that goes. |
| `GET /api/services/{id}/files/content?path=/data/a.zip` | Downloads a file. `POST` saves the request's body as one. |
| `POST /api/services/{id}/databases` | Adds a database, such as `{"host_id": 3, "name": "luckperms"}`. `GET` lists them with their passwords. |
| `POST /api/services/{id}/schedules` | Adds a schedule, such as `{"cron": "0 4 * * *", "timezone": "Europe/Amsterdam", "action": "restart"}`. For several steps, send `"steps": [{"action": "command", "command": "say Restarting soon"}, {"action": "wait", "seconds": 300}, {"action": "restart"}]` instead of `action`. `GET` lists them, and `PUT .../schedules/{schedule}` replaces one. |
| `POST /api/services/{id}/backups` | Makes a backup. `GET` lists them, and `GET /api/services/{id}/backups/{backup}` downloads one. |
| `PUT /api/services/{id}/settings` | Sets its limits, such as `{"memory_mb": 512, "cpus": 1, "disk_mb": 2000}`. Limits you leave out are removed. |
| `DELETE /api/services/{id}` | Removes it with all of its data |
| `GET /api/templates` | Lists what you can add |
| `GET /api/nodes` | Lists nodes |
| `GET /api/allocations` | Lists the ports of all nodes |

Send JSON with `Content-Type: application/json`. Errors come back as `{"error": "..."}`.

## AI assistants

Assistants that support MCP can manage services through `https://panel.example.com/api/mcp` (Streamable HTTP), with an API key in the header `Authorization: Bearer volta_...`. Assistants that can only log in with OAuth don't work yet.

They can add, start, stop and restart services, send commands, read logs, change files, make backups and manage schedules. They can't remove services, and passwords in a service's settings are hidden, but they can read any file of a service. Use a read-only key if an assistant should only look.
