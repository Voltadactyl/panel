# Nodes

Nodes are the servers your services run on. The panel's own server is the first one, and runs everything. Other nodes run game servers from eggs with Wings, either the one from [Pterodactyl](https://github.com/pterodactyl/wings) or the one from [Calagopus](https://github.com/calagopus/wings). Choose **Add node** under **Admin**, **Nodes**, and run the commands you get on that server.

- **Allocations:** the ports on a node that services can open to the internet. Open a node to add them, as single ports or ranges. A service can then use a free one as its public port.
- **When a node is offline:** its services keep running, and the panel reconnects by itself.
- **Which servers:** once there's a node with Wings, new game servers from eggs always go there. Those you already have stay where they are.
- **Connections:** the panel has to reach Wings on its port (usually 8080) and on its SFTP port, and Wings has to reach the panel. Use HTTPS for both.
- **Files:** Wings has its own SFTP server, and a service's **Files** page shows how to log in. Accounts with two-factor login can't use it, because Wings can't ask for the code.
- **Not possible there yet:** moving services, S3 buckets for backups, searching in files, and a shell.

## Nodes without Wings

Before version 0.1, the panel could also use Docker on another server over SSH. You can't add those anymore. Any you still have keep working: move their services to the panel's own server on the service's **Manage** page, and then remove the node.
