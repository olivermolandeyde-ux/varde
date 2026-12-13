# secrets/

Oliver's own server access, committed on his explicit request so that a later session
(or the agent that builds Tindr OS) can find it. The repository is private. This folder
holds a **private SSH key**: never copy it elsewhere, never push this branch to the
GitLab mirror, never paste its contents into logs or reports.

- `azure-vm/konfidensiell-server` – private key (`chmod 600` after cloning).
- `azure-vm/vm-oliver-server-prod-eno.pub` – public key.
- `azure-vm/vm-oliver-server-prod-eno-README.md` – how to enter the VM. The paths in it
  are for Oliver's Mac; on another machine put the key where you like and use `-i`.

The VM is not used by Varde. Use it only when Oliver asks for it.

**A mail server runs on the VM (Oliver, 13 Dec 2026). Do not stop, kill, restart,
reconfigure or "clean up" anything on it. No `sudo`, no package changes, no firewall
(NSG) changes, no deallocating the VM (that would stop the mail).** The README in
`azure-vm/` suggests deallocating the VM to save cost: ignore that.
