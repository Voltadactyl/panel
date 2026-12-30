# Unpacks the archive $FROM into the folder $TO.
set -e
mkdir -p -- "$TO"
case "$(printf %s "$FROM" | tr '[:upper:]' '[:lower:]')" in
  *.zip | *.jar | *.mrpack)
    # 1 only is a warning.
    timeout 3600 unzip -o -q "$FROM" -d "$TO" < /dev/null 2>&1 || [ $? = 1 ] ;;
  *) timeout 3600 tar --extract --file "$FROM" --directory "$TO" --no-same-owner 2>&1 ;;
esac
