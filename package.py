"""Assemble clean, auditable ZIPs. Run after building the release binaries."""
from pathlib import Path
from hashlib import sha256
from zipfile import ZipFile, ZIP_DEFLATED
import argparse
import subprocess
import tempfile
import shutil

ROOT = Path(__file__).resolve().parent
COMMON = ['Install.cmd','Install.ps1','Install-CoreTemp.ps1','Install-HaloBattery.ps1','LOCAL-CHANGES.md','README.md','NOTICE.md','CHANGELOG.md','LICENSE','config.toml','BUILD.md']
RES = ['docs/logo.png','docs/settings-look.png','docs/dock.png','docs/localsend.png','docs/about.png']
EXTRA = ['Syncthing.md','LAN.txt','Server.txt']
BINS = ['smooth.exe','Silky/send.exe','Silky/Silky.dll','Silky/Silky.deps.json','Silky/Silky.runtimeconfig.json']

def digest(file):
    return sha256(file.read_bytes()).hexdigest()

def package(binaries, out, edition):
    name = 'Smooth-Orbit-' + edition
    with tempfile.TemporaryDirectory() as work:
        dest = Path(work)/name
        manifest = {}
        for name in ('HaloBattery-2.1.1.zip','HaloBattery-2.1.1-source.zip','NOTICE.md','LICENSE','THIRD_PARTY_LICENSES.md'):
            source = ROOT/'third-party'/'HaloBattery'/name
            manifest[source.relative_to(ROOT).as_posix()] = source
        for file in COMMON + RES + (EXTRA if edition=='Enhanced' else []):
            manifest[file] = ROOT/file
        manifest['modules/servers.py'] = ROOT/'crates/shell/src/servers.py'
        for f in BINS:
            manifest['bin/'+f] = binaries/f
        for file, source in manifest.items():
            target = dest/file
            target.parent.mkdir(parents=True,exist_ok=True)
            shutil.copyfile(source,target)
        lines = [digest(dest/f)+'  '+f+'\n' for f in sorted(manifest)]
        (dest/'SHA256SUMS').write_bytes(''.join(lines).encode())
        subprocess.run(['powershell.exe','-NoProfile','-ExecutionPolicy','Bypass','-File','Install.ps1','-VerifyOnly'],cwd=dest,check=True)
        path=out/(name+'.zip')
        with ZipFile(path,'w',ZIP_DEFLATED,compresslevel=9) as z:
            for file in sorted([*manifest,'SHA256SUMS']):
                z.write(dest/file,name+'/'+file)
        with ZipFile(path) as z:
            if z.testzip() is not None:
                raise RuntimeError('Archive damaged')
        return digest(path)+'  '+path.name+'\n'

if __name__ == '__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('bin',type=Path)
    parser.add_argument('out',type=Path)
    args=parser.parse_args()
    subprocess.run(['powershell.exe','-NoProfile','-ExecutionPolicy','Bypass','-File',str(ROOT/'Prepare-HaloBundle.ps1')],check=True)
    args.out.mkdir(parents=True,exist_ok=True)
    text=''.join(package(args.bin,args.out,e) for e in ('Standard','Enhanced'))
    (args.out/'SHA256SUMS.txt').write_bytes(text.encode())
    print(text)

