/** Match the clone addresses accepted by the desktop repository command. */
export function githubSlug(value: string): string | null {
  const address = value.trim();
  const prefix = [
    "https://github.com/",
    "ssh://git@github.com/",
    "git@github.com:",
  ].find((candidate) => address.startsWith(candidate));
  const slug = prefix
    ? address.slice(prefix.length).replace(/\.git$/, "")
    : address;
  const [owner, name, ...rest] = slug.split("/");
  if (rest.length || !owner || !name || owner.length > 39 || name.length > 100)
    return null;
  if (!/^[a-z\d](?:[a-z\d-]*[a-z\d])?$/i.test(owner)) return null;
  if (!/^[a-z\d_.][a-z\d._-]*$/i.test(name) || name.endsWith(".")) return null;
  return slug;
}
