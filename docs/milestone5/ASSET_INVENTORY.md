# Local reference inventory

inventory.py reads the user-specified directory and records archive listings under out/m5/library. Only bounded VRM and license metadata was inspected inside archives. See local_inventory.json for counts and embedded terms. No supplied asset was modified, uploaded, bundled or used as generated geometry.

| Local item | Observation | Treatment |
|---|---|---|
| Business Female 03 / Male 03 | 5,808 / 4,938 vertices, 8,438 / 7,810 triangles, 80 bones and 175 morph targets each | MIT notice alongside separate embedded VRM terms. Metadata only |
| Microsoft Rocketbox | 728 FBX, 120 MAX and 2,060 TGA entries | Archive inventory only |
| Human base meshes 1.4.1 | BLEND and previews | Terms unverified |
| Rain 3.4 | BLEND | No separate local license established |
| Sendagaya Shino | 22,778 vertices, 31,211 triangles, 17 materials, 41 morph targets | Other license and linked terms. Metadata only |

Blender was unavailable. These totals come from archive directories and glTF declarations, without validating every buffer or deduplicating shared vertices. Reproduce with `python docs/milestone5/inventory.py "$HOME/Downloads/assetss"`.
