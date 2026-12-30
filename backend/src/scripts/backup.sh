# Packs every folder in /data into one file. Its name only appears once it's complete.
set -e
cd /data
trap 'rm -f "/backups/$FILE.part"' EXIT
# 1 means that a file changed in the meantime, which is fine.
tar --create --file "/backups/$FILE.part" --use-compress-program 'gzip -1' --numeric-owner \
  --exclude .voltadactyl-restore --warning no-file-changed --warning no-file-ignored \
  -- * || [ $? -eq 1 ]
mv "/backups/$FILE.part" "/backups/$FILE"
stat --format %s "/backups/$FILE"
