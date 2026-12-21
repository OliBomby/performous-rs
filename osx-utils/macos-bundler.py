"""Relink and verify the app staged by cargo dist macos."""
from pathlib import Path
from re import findall
import subprocess
import sys


def dedupe_rpaths():
	# dylibbundler can write the same LC_RPATH entry into a dylib more than once when
	# it's a shared transitive dependency of several bundled libraries. Recent dyld
	# versions hard-reject duplicate LC_RPATH entries at load time ("Library not
	# loaded... duplicate LC_RPATH"), so strip the extras here.
	bundle_lib_dir = Path(f"{performous_out_dir}/Performous.app/Contents/Resources/lib")
	targets = list(bundle_lib_dir.glob("*.dylib")) + [Path(f"{performous_out_dir}/Performous.app/Contents/MacOS/Performous")]
	for target in targets:
		result = subprocess.run(["otool", "-l", str(target)], capture_output=True, text=True, check=True)
		rpaths = findall(r"cmd LC_RPATH\n\s+cmdsize \d+\n\s+path (.*?) \(offset \d+\)", result.stdout)
		seen = set()
		changed = False
		for rpath in rpaths:
			if rpath in seen:
				subprocess.run(["install_name_tool", "-delete_rpath", rpath, str(target)], check=True)
				changed = True
			else:
				seen.add(rpath)
		if changed:
			# Match dylibbundler's own signing invocation rather than a bare re-sign
			# so nothing dylibbundler relied on gets silently dropped here.
			subprocess.run(["codesign", "--force", "--deep", "--preserve-metadata=entitlements,requirements,flags,runtime", "--sign", "-", str(target)], check=True)

def verify_bundle():
	# Guards against shipping a .dmg with a broken .app inside it:
	# partial build/install, dylibbundler run that silently skipped a dependency,
	# or leftover stale files from a previous run under --no-clean can all produce an
	# .app that "successfully" builds but doesn't work.
	print("--- Verifying the bundle is self-contained and launches...")
	app_dir = performous_out_dir / "Performous.app"
	exe = app_dir / "Contents/MacOS/Performous"
	res_dir = app_dir / "Contents/Resources"
	lib_dir = res_dir / "lib"

	if not exe.is_file():
		raise RuntimeError(f"Bundle verification failed: executable not found at {exe}")

	# Game data (themes/sounds/shaders/config/etc) must have been installed alongside
	# the executable -- a build that only produces the raw binary is not a usable app.
	for required in ["themes", "sounds", "shaders", "config", "backgrounds"]:
		required_dir = res_dir / required
		if not required_dir.is_dir() or not any(required_dir.iterdir()):
			raise RuntimeError(f"Bundle verification failed: {required_dir} is missing or empty -- game data was not installed into the bundle.")

	if not lib_dir.is_dir() or not any(lib_dir.glob("*.dylib")):
		raise RuntimeError(f"Bundle verification failed: {lib_dir} has no bundled dylibs -- dependencies were not relinked into the bundle.")

	# No remaining references to the build machine's MacPorts prefix: everything must run standalone
	targets = [exe] + list(lib_dir.glob("*.dylib"))
	external_refs = []
	for target in targets:
		result = subprocess.run(["otool", "-L", str(target)], capture_output=True, text=True, check=True)
		for line in result.stdout.splitlines()[1:]:
			dep = line.strip().split(" (")[0]
			if dep.startswith("@executable_path") or dep.startswith("/usr/lib/") or dep.startswith("/System/"):
				continue
			external_refs.append((str(target.relative_to(app_dir)), dep))
	if external_refs:
		details = "\n".join(f"  {t}: {d}" for t, d in external_refs)
		raise RuntimeError(f"Bundle verification failed: found dependencies not relinked into the bundle (the .app is not standalone):\n{details}")

	# The bundle must actually launch: dyld resolves every dependency before main() runs, so invoke --version
	# to run without needing a display, audio device, or GUI event loop.
	try:
		result = subprocess.run([str(exe), "--version"], capture_output=True, text=True, timeout=30)
	except subprocess.TimeoutExpired:
		raise RuntimeError("Bundle verification failed: Performous.app did not respond within 30s.")
	if result.returncode != 0:
		crash_info = ""
		if result.returncode < 0:
			try:
				lldb_result = subprocess.run(
					["lldb", "-b", "-o", "run", "-o", "bt all", "--", str(exe), "--version"],
					capture_output=True, text=True, timeout=30,
				)
				crash_info = f"\n\n--- lldb backtrace (best-effort) ---\n{lldb_result.stdout}\n{lldb_result.stderr}"
			except (subprocess.TimeoutExpired, FileNotFoundError) as lldb_error:
				crash_info = f"\n\n--- lldb backtrace unavailable: {lldb_error} ---"
		raise RuntimeError(f"Bundle verification failed: Performous.app failed to launch (exit {result.returncode}):\n{result.stdout}\n{result.stderr}{crash_info}")
	print(f"--- Bundle verified OK: {result.stdout.strip()}")


if __name__ == "__main__":
    performous_out_dir = Path(sys.argv[1])
    contents = performous_out_dir / "Performous.app" / "Contents"
    subprocess.run([
        "dylibbundler", "-od", "-b", "-x", contents / "MacOS/Performous",
        "-d", contents / "Resources/lib", "-p", "@executable_path/../Resources/lib/",
    ], check=True)
    dedupe_rpaths()
    subprocess.run(["codesign", "--force", "--deep", "--sign", "-", contents.parent], check=True)
    verify_bundle()
