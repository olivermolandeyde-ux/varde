# vm-oliver-server-prod-eno

| | |
|---|---|
| Subscription | Microsoft Azure Sponsorship |
| Resource group | rg-oliver-server-prod-eno (Norway East) |
| Public IP | 20.251.112.95 (static) |
| OS / size | Ubuntu 24.04 LTS, Standard_B2als_v2 (2 vCPU, 4 GB) |
| User | azureuser (SSH key only, no password) |

## Key files (in ~/Downloads)

- `vm-oliver-server-prod-eno` – PRIVATE key. Keep secret, never share or commit. Must be `chmod 600`.
- `vm-oliver-server-prod-eno.pub` – public key. Already installed on the VM; safe to share.

## Enter the VM

```bash
chmod 600 /Users/olivermoland/Documents/konfidensiell-server/konfidensiell-server
ssh -o IdentitiesOnly=yes -i /Users/olivermoland/Documents/konfidensiell-server/konfidensiell-server azureuser@20.251.112.95
```

`IdentitiesOnly=yes` stops your SSH agent from offering other keys first
(otherwise: "Too many authentication failures").

Optional shortcut – add to `~/.ssh/config`:

```
Host oliver
    HostName 20.251.112.95
    User azureuser
    IdentityFile /Users/olivermoland/Documents/konfidensiell-server/konfidensiell-server
    IdentitiesOnly yes
```

Then just: `ssh oliver`

Copy files: `scp -i /Users/olivermoland/Documents/konfidensiell-server/konfidensiell-server -o IdentitiesOnly=yes file.txt azureuser@20.251.112.95:~`

Root: `sudo -i` (no password needed).

## Setting up on your Mac

Open **Terminal** (Cmd+Space, type "Terminal"). Move the keys from Downloads into `~/.ssh`:

```bash
mkdir -p ~/.ssh && chmod 700 ~/.ssh
mv ~/Downloads/vm-oliver-server-prod-eno ~/Downloads/vm-oliver-server-prod-eno.pub ~/.ssh/
chmod 600 ~/.ssh/vm-oliver-server-prod-eno
```

After moving, use `~/.ssh/vm-oliver-server-prod-eno` instead of `~/Downloads/...`
in the commands above (and in `~/.ssh/config`). Edit the config with:
`nano ~/.ssh/config` (Ctrl+O to save, Ctrl+X to exit).

If the Mac shows "UNPROTECTED PRIVATE KEY FILE", run the `chmod 600` line again.

## Lost the key?

Reset it from Azure (replaces the key for azureuser):

```bash
az vm user update -g rg-oliver-server-prod-eno -n vm-oliver-server-prod-eno \
  -u azureuser --ssh-key-value "$(cat new-key.pub)"
```

## TLS certificate for email (optional)

Let's Encrypt needs a DNS name pointing to 20.251.112.95 (your own A record,
e.g. `mail.example.com`, plus an MX record for the domain).

```bash
sudo apt update && sudo apt install -y certbot
sudo certbot certonly --standalone -d mail.example.com
# certs land in /etc/letsencrypt/live/mail.example.com/
#   fullchain.pem  -> certificate (Postfix smtpd_tls_cert_file / Dovecot ssl_cert)
#   privkey.pem    -> private key (Postfix smtpd_tls_key_file / Dovecot ssl_key)
```

Port 80 must be reachable for certbot (it is – NSG allows all). Renewal runs automatically.

## Notes

- NSG `nsg-vm-oliver-server-prod-eno` allows ALL inbound traffic. Lock it down to
  needed ports (22, 25, 587, 993, 80) after testing.
- Outbound port 25 is very likely blocked by Azure on Sponsorship subscriptions:
  inbound mail works; for outbound use a relay on 587/465 or ask Microsoft Support.
- Stop the VM when not in use to save cost:
  `az vm deallocate -g rg-oliver-server-prod-eno -n vm-oliver-server-prod-eno`
