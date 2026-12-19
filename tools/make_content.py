#!/usr/bin/env python3
"""Собирает набор для приложения из папки assets вашего APK.

Использование:  python3 tools/make_content.py <папка assets из APK> <куда сложить>

* packs/*.atp  — паки из assets/packs (копируются как есть);
* packs/<имя>.atp — старые паки-папки из assets/scenes/<имя> (christmas, common, jungle,
  newstickman, puppet, stickman) превращаются в обычные .atp;
* scenes/*.ats  — демо-сцены из assets/demos.
Это ваш собственный контент: в публичный репозиторий его не кладём (.gitignore это запрещает).
"""
import io, json, os, shutil, sys, zipfile
import xml.etree.ElementTree as ET


def zip_dir_as_ati(item_dir, pack, sname):
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as z:
        for root, _, files in os.walk(item_dir):
            for f in sorted(files):
                full = os.path.join(root, f)
                z.write(full, os.path.relpath(full, item_dir).replace(os.sep, "/"))
        if not os.path.exists(os.path.join(item_dir, "meta.txt")):
            z.writestr("meta.txt", json.dumps({"pack": pack, "name": sname, "appVersion": 0}))
    return buf.getvalue()


def legacy_folder_to_atp(folder, pack, out_path):
    manifest = ET.parse(os.path.join(folder, "manifest.xml")).getroot()
    items = []
    for it in manifest.iter("item"):
        sname = it.get("sname")
        if sname and os.path.isfile(os.path.join(folder, sname, "model.xml")):
            items.append((sname, it.get("set") or ""))
    with zipfile.ZipFile(out_path, "w", zipfile.ZIP_DEFLATED) as z:
        lines = ['<?xml version="1.0" encoding="utf-8"?>', '<manifest name="%s">' % pack, "<items>"]
        for sname, st in items:
            lines.append('<item sname="%s" set="%s" fullname="%s:%s"/>' % (sname, st, pack, sname))
        lines += ["</items>", "</manifest>"]
        z.writestr("manifest.xml", "\n".join(lines))
        z.writestr("meta.txt", json.dumps({"mSysName": pack, "mHumanName": "", "mAuthor": "", "version": 1}))
        for sname, _ in items:
            z.writestr("items/%s.ati" % sname, zip_dir_as_ati(os.path.join(folder, sname), pack, sname))
        for f in os.listdir(folder):
            if f.startswith("translate_") and f.endswith(".xml"):
                z.write(os.path.join(folder, f), f)
    return len(items)


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    assets, out = sys.argv[1], sys.argv[2]
    os.makedirs(os.path.join(out, "packs"), exist_ok=True)
    os.makedirs(os.path.join(out, "scenes"), exist_ok=True)
    n_packs = n_demos = n_legacy = 0
    packs_dir = os.path.join(assets, "packs")
    for f in sorted(os.listdir(packs_dir)) if os.path.isdir(packs_dir) else []:
        if f.endswith(".atp"):
            shutil.copy(os.path.join(packs_dir, f), os.path.join(out, "packs", f))
            n_packs += 1
    scenes_dir = os.path.join(assets, "scenes")
    for d in sorted(os.listdir(scenes_dir)) if os.path.isdir(scenes_dir) else []:
        folder = os.path.join(scenes_dir, d)
        if os.path.isfile(os.path.join(folder, "manifest.xml")):
            n = legacy_folder_to_atp(folder, d, os.path.join(out, "packs", d + ".atp"))
            print("пак-папка %-12s -> %s.atp, моделей %d" % (d, d, n))
            n_legacy += 1
    demos_dir = os.path.join(assets, "demos")
    for f in sorted(os.listdir(demos_dir)) if os.path.isdir(demos_dir) else []:
        if f.endswith(".ats"):
            shutil.copy(os.path.join(demos_dir, f), os.path.join(out, "scenes", f))
            n_demos += 1
    print("готово: паков %d, старых паков-папок %d, демо-сцен %d" % (n_packs, n_legacy, n_demos))


if __name__ == "__main__":
    main()
