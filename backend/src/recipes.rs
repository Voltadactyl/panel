//! Writes a Dockerfile for repositories that don't have one.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde_json::Value;

use crate::templates::Env;

/// The version of Node.js for apps that don't ask for one.
const NODE: u32 = 24;
const PYTHON: &str = "3.13";
const PHP: &str = "8.4";
const RUBY: &str = "3.4";

/// A repository's code. Links that lead out of it don't work, because they could show files of
/// the panel itself.
pub struct Files {
    root: PathBuf,
}

impl Files {
    pub fn new(root: &Path) -> Option<Self> {
        let root = root.canonicalize().ok()?;
        Some(Self { root })
    }

    fn find(&self, name: &str) -> Option<PathBuf> {
        let path = self.root.join(name).canonicalize().ok()?;
        path.starts_with(&self.root).then_some(path)
    }

    fn has(&self, name: &str) -> bool {
        self.find(name).is_some_and(|path| path.is_file())
    }

    pub fn read(&self, name: &str) -> Option<String> {
        let path = self.find(name)?;
        let details = path.metadata().ok()?;
        if !details.is_file() || details.len() > 5_000_000 {
            return None;
        }
        fs::read(path)
            .ok()
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    }

    /// The names of what's in a folder, in order.
    fn list(&self, folder: &str) -> Vec<String> {
        let entries = self.find(folder).and_then(|path| fs::read_dir(path).ok());
        let mut names: Vec<_> = entries
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .collect();
        names.sort();
        names
    }

    fn first<'a>(&self, names: &[&'a str]) -> Option<&'a str> {
        names.iter().copied().find(|name| self.has(name))
    }
}

/// What someone chose instead of what the panel would do.
#[derive(Clone, Copy, Default)]
pub struct Commands<'a> {
    pub build: &'a str,
    pub start: &'a str,
}

pub struct Recipe {
    /// Such as "Next.js".
    pub name: String,
    pub dockerfile: String,
}

/// Finds out what kind of app this is and how to run it.
pub fn write(files: &Files, commands: Commands, env: &Env) -> Result<Recipe, String> {
    let procfile = files.read("Procfile");
    let started = procfile.as_deref().and_then(start_from_procfile);
    let commands = Commands {
        start: if commands.start.is_empty() {
            started.unwrap_or_default()
        } else {
            commands.start
        },
        ..commands
    };
    let is_python = ["requirements.txt", "pyproject.toml", "Pipfile", "manage.py"];
    if files.has("composer.json") || files.has("index.php") {
        Ok(php(files, commands, env))
    } else if files.has("Gemfile") {
        ruby(files, commands)
    } else if files.first(&is_python).is_some() {
        python(files, commands)
    } else if files.has("package.json") {
        node(files, commands, env)
    } else if files.has("go.mod") {
        go(files, commands)
    } else if files.has("Cargo.toml") {
        rust(files, commands)
    } else if let Some(folder) = ["", "public/", "dist/", "docs/"]
        .into_iter()
        .find(|folder| files.has(&format!("{folder}index.html")))
    {
        Ok(website(folder))
    } else if let Some(file) = files.first(&PYTHON_FILES) {
        python_with(files, commands, Some(file))
    } else {
        Err(
            "The repository has no Dockerfile, and the panel can't tell what kind of app it is. \
             It knows Node.js, Python, PHP, Ruby, Go, Rust and plain websites. For anything else, \
             add a Dockerfile."
                .into(),
        )
    }
}

fn start_from_procfile(text: &str) -> Option<&str> {
    let find = |kind: &str| {
        text.lines()
            .find_map(|line| {
                line.trim()
                    .strip_prefix(kind)?
                    .trim_start()
                    .strip_prefix(':')
            })
            .map(str::trim)
            .filter(|command| !command.is_empty())
    };
    find("web").or_else(|| find("worker"))
}

/// A shell command in a form that Docker doesn't change.
fn shell(instruction: &str, command: &str) -> String {
    format!(
        "{instruction} {}\n",
        serde_json::json!(["sh", "-c", command])
    )
}

fn no_start(kind: &str) -> String {
    format!(
        "The panel found a {kind} app but not how to start it. Enter a start command, or add a \
         Dockerfile."
    )
}

/// Serves the folder /site of an earlier step.
fn serve(from: &str, is_app: bool) -> String {
    // The pages of an app only exist in the browser, so it gets every address.
    let page = if is_app { " /index.html" } else { "" };
    format!(
        "FROM caddy:2-alpine\n\
         COPY {from} /site\n\
         COPY <<'EOF' /etc/caddy/Caddyfile\n\
         :{{$PORT}} {{\n\
         \troot * /site\n\
         \tencode gzip\n\
         \t@hidden path */.*\n\
         \t@known path /.well-known/*\n\
         \thandle @known {{\n\
         \t\tfile_server\n\
         \t}}\n\
         \thandle @hidden {{\n\
         \t\trespond 404\n\
         \t}}\n\
         \thandle {{\n\
         \t\ttry_files {{path}} {{path}}.html {{path}}/index.html{page}\n\
         \t\tfile_server\n\
         \t}}\n\
         }}\n\
         EOF\n"
    )
}

fn website(folder: &str) -> Recipe {
    Recipe {
        name: "website".into(),
        dockerfile: serve(&format!("./{folder}"), false),
    }
}

/// The variables that end up in the pages of a website, which the build needs.
fn public_env(env: &Env) -> String {
    const PUBLIC: [&str; 7] = [
        "NEXT_PUBLIC_",
        "VITE_",
        "PUBLIC_",
        "REACT_APP_",
        "NUXT_PUBLIC_",
        "GATSBY_",
        "EXPO_PUBLIC_",
    ];
    env.iter()
        .filter(|(name, value)| {
            PUBLIC.iter().any(|start| name.starts_with(start))
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                && !value.contains(char::is_control)
        })
        .map(|(name, value)| {
            let value = value
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('$', "\\$");
            format!("ENV {name}=\"{value}\"\n")
        })
        .collect()
}

/// The first number in a version such as v20.1 or ^20.
fn major(version: &str) -> Option<u32> {
    let start = version.find(|char: char| char.is_ascii_digit())?;
    let digits = version[start..].split(|char: char| !char.is_ascii_digit());
    digits.into_iter().next()?.parse().ok()
}

fn node_version(files: &Files, package: &Value) -> u32 {
    let from_file = files
        .first(&[".nvmrc", ".node-version"])
        .and_then(|name| major(&files.read(name)?));
    if let Some(version) = from_file {
        return version;
    }
    let wanted = package["engines"]["node"].as_str().unwrap_or_default();
    match major(wanted) {
        // "At least this one" is also fine with a newer one.
        Some(version) if wanted.contains('>') && !wanted.contains('<') => version.max(NODE),
        Some(version) => version,
        None => NODE,
    }
}

/// How to install a Node.js app's packages, and how to run its scripts.
struct Packages {
    name: &'static str,
    /// Gets the package manager itself.
    prepare: Option<String>,
    install: &'static str,
    cache: &'static str,
}

fn packages(files: &Files, package: &Value) -> Packages {
    let wanted = package["packageManager"].as_str().unwrap_or_default();
    let (wanted, version) = wanted.split_once('@').unwrap_or((wanted, ""));
    let version = version.split('+').next().unwrap_or_default();
    let version_ok = version
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b));
    let version = if version_ok { version } else { "" };
    if files.has("bun.lock") || files.has("bun.lockb") || wanted == "bun" {
        Packages {
            name: "bun",
            prepare: None,
            install: "bun install",
            cache: "/root/.bun/install/cache",
        }
    } else if files.has("pnpm-lock.yaml") || wanted == "pnpm" {
        let lock = files.read("pnpm-lock.yaml").unwrap_or_default();
        let lock = lock
            .lines()
            .find_map(|line| line.strip_prefix("lockfileVersion:"));
        let version = match (version, lock.and_then(major)) {
            ("", Some(5)) => "7",
            ("", Some(6)) => "8",
            ("", _) => "10",
            (version, _) => version,
        };
        Packages {
            name: "pnpm",
            prepare: Some(format!("npm install -g pnpm@{version}")),
            install: if lock.is_some() {
                "pnpm install --frozen-lockfile"
            } else {
                "pnpm install"
            },
            cache: "/root/.local/share/pnpm/store",
        }
    } else if files.has("yarn.lock") || wanted == "yarn" {
        let is_new = files.has(".yarnrc.yml") || major(version).is_some_and(|major| major > 1);
        Packages {
            name: "yarn",
            prepare: Some(if is_new {
                "npm install -g --force corepack && corepack enable".into()
            } else {
                "npm install -g --force yarn@1".into()
            }),
            install: if is_new {
                "yarn install --immutable"
            } else {
                "yarn install --frozen-lockfile"
            },
            cache: "/usr/local/share/.cache/yarn",
        }
    } else {
        Packages {
            name: "npm",
            prepare: None,
            install: if files.has("package-lock.json") {
                "npm ci"
            } else {
                "npm install"
            },
            cache: "/root/.npm",
        }
    }
}

/// The steps that install packages and build a Node.js app in /app.
fn node_steps(files: &Files, package: &Value, build: &str, env: &Env, stage: &str) -> String {
    let manager = packages(files, package);
    let image = if manager.name == "bun" {
        "oven/bun:1".into()
    } else {
        format!("node:{}", node_version(files, package))
    };
    let mut text = format!("FROM {image}{stage}\nWORKDIR /app\n");
    if let Some(prepare) = &manager.prepare {
        text += &format!("RUN {prepare}\n");
    }
    text += "COPY . .\n";
    text += &public_env(env);
    let cache = format!("RUN --mount=type=cache,target={}", manager.cache);
    text += &shell(&cache, manager.install);
    if !build.is_empty() {
        // Frameworks build for production by themselves, and the packages for that are needed.
        text += "ENV CI=true NEXT_TELEMETRY_DISABLED=1\n";
        text += &shell("RUN", build);
    }
    text
}

fn node(files: &Files, commands: Commands, env: &Env) -> Result<Recipe, String> {
    let package: Value = files
        .read("package.json")
        .and_then(|text| serde_json::from_str(text.trim_start_matches('\u{feff}')).ok())
        .ok_or("The panel can't read package.json.")?;
    let script = |name: &str| {
        package["scripts"][name]
            .as_str()
            .filter(|text| !text.is_empty())
    };
    let uses = |name: &str| {
        ["dependencies", "devDependencies"]
            .iter()
            .any(|kind| !package[*kind][name].is_null())
    };
    let manager = packages(files, &package).name;
    let build = match (commands.build, script("build")) {
        ("", Some(_)) => format!("{manager} run build"),
        (build, _) => build.into(),
    };
    let name = [
        ("next", "Next.js"),
        ("nuxt", "Nuxt"),
        ("astro", "Astro"),
        ("@sveltejs/kit", "SvelteKit"),
        ("@remix-run/react", "Remix"),
        ("@angular/core", "Angular"),
        ("react-scripts", "React"),
        ("@nestjs/core", "NestJS"),
        ("discord.js", "Discord bot"),
        ("vite", "Vite"),
        ("express", "Express"),
    ]
    .into_iter()
    .find(|(package, _)| uses(package))
    .map_or("Node.js", |(_, name)| name);

    // These start scripts are only meant for working on the app.
    let is_for_work = |start: &str| {
        [
            "react-scripts start",
            "vite",
            "ng serve",
            "webpack serve",
            "webpack-dev-server",
            "astro dev",
            "parcel",
            "gatsby develop",
            "vue-cli-service serve",
        ]
        .iter()
        .any(|tool| start.trim_start().starts_with(tool))
    };
    let runtime = if manager == "bun" { "bun" } else { "node" };
    let file = package["main"]
        .as_str()
        .filter(|name| files.has(name))
        .or_else(|| {
            files.first(&[
                "index.js",
                "server.js",
                "app.js",
                "main.js",
                "bot.js",
                "index.mjs",
                "index.ts",
                "server.ts",
                "src/index.js",
                "src/index.ts",
            ])
        });
    let start = if !commands.start.is_empty() {
        Some(commands.start.to_owned())
    } else if script("start").is_some_and(|start| !is_for_work(start)) {
        Some(format!("{manager} run start"))
    } else if uses("next") {
        Some("npx next start".into())
    } else if uses("nuxt") {
        Some("node .output/server/index.mjs".into())
    } else if build.is_empty() {
        let file = file.ok_or_else(|| no_start("Node.js"))?;
        Some(format!("{runtime} '{}'", file.replace('\'', "'\\''")))
    } else {
        None
    };
    let dockerfile = if let Some(start) = start {
        let steps = node_steps(files, &package, &build, env, "");
        steps + "ENV NODE_ENV=production\n" + &shell("CMD", &start)
    } else {
        // It only makes a website, so that's all there is to run.
        let find = "for folder in dist build out .output/public _site www public; do \
                    page=$(find \"$folder\" -name index.html 2>/dev/null | \
                    awk -F/ 'NR == 1 || NF < least { least = NF; page = $0 } END { print page }'); \
                    if [ -n \"$page\" ]; then cp -r \"$(dirname \"$page\")\" /site; exit 0; fi; \
                    done; echo 'The build made no website, and there is no start script.'; exit 1";
        let is_app = !uses("astro") && !uses("gatsby");
        node_steps(files, &package, &build, env, " AS build")
            + &shell("RUN", find)
            + &serve("--from=build /site", is_app)
    };
    Ok(Recipe {
        name: name.into(),
        dockerfile,
    })
}

const PYTHON_FILES: [&str; 14] = [
    "main.py",
    "app.py",
    "server.py",
    "wsgi.py",
    "asgi.py",
    "application.py",
    "api.py",
    "run.py",
    "bot.py",
    "app/main.py",
    "app/__init__.py",
    "src/main.py",
    "src/app.py",
    "streamlit_app.py",
];

fn python(files: &Files, commands: Commands) -> Result<Recipe, String> {
    python_with(files, commands, files.first(&PYTHON_FILES))
}

/// A web framework's app in a file, as module:name.
fn python_app(files: &Files, class: &str) -> Option<String> {
    PYTHON_FILES.iter().find_map(|file| {
        let text = files.read(file)?;
        let module = file.trim_end_matches(".py").trim_end_matches("/__init__");
        let module = module.replace('/', ".");
        let name = text.lines().find_map(|line| {
            let (name, value) = line.split_once('=')?;
            let name = name.split(':').next()?.trim_end();
            let is_name =
                !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
            let value = value.trim_start();
            let value = value
                .rsplit_once(&format!(".{class}("))
                .map_or(value, |_| class);
            (is_name && value.starts_with(class)).then_some(name)
        });
        if let Some(name) = name {
            return Some(format!("{module}:{name}"));
        }
        let has_factory = text.lines().any(|line| line.starts_with("def create_app("));
        (class == "Flask" && has_factory).then(|| format!("{module}:create_app()"))
    })
}

fn python_with(files: &Files, commands: Commands, file: Option<&str>) -> Result<Recipe, String> {
    let wanted = files
        .read(".python-version")
        .or_else(|| files.read("runtime.txt"))
        .unwrap_or_default();
    let wanted = wanted.trim().trim_start_matches("python-");
    let parts: Vec<_> = wanted.split('.').take(2).collect();
    let is_version = parts.len() == 2
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()));
    let version = if is_version {
        parts.join(".")
    } else {
        PYTHON.into()
    };
    let mut text = format!(
        "FROM python:{version}\n\
         WORKDIR /app\n\
         ENV PYTHONUNBUFFERED=1 PIP_ROOT_USER_ACTION=ignore PIP_DISABLE_PIP_VERSION_CHECK=1\n\
         COPY . .\n"
    );
    let cache = "RUN --mount=type=cache,target=/root/.cache";
    let mut add = "pip install";
    if files.has("uv.lock") {
        text += "ENV UV_LINK_MODE=copy PATH=/app/.venv/bin:$PATH\n";
        text += &shell(cache, "pip install uv && uv sync --frozen --no-dev");
        add = "uv pip install";
    } else if files.has("poetry.lock") {
        let install = "pip install poetry && poetry config virtualenvs.create false && \
                       poetry install --only main --no-root";
        text += &shell(cache, install);
    } else if files.has("requirements.txt") {
        text += &shell(cache, "pip install -r requirements.txt");
    } else if files.has("Pipfile") {
        let lock = if files.has("Pipfile.lock") {
            "--deploy"
        } else {
            "--skip-lock"
        };
        let install = format!("pip install pipenv && pipenv install --system {lock}");
        text += &shell(cache, &install);
    } else if files.has("pyproject.toml") {
        text += &shell(cache, "pip install .");
    }

    let folders = files.list(".");
    let django = folders
        .iter()
        .find(|folder| files.has(&format!("{folder}/wsgi.py")))
        .filter(|_| files.has("manage.py"));
    let needed = ["requirements.txt", "pyproject.toml", "Pipfile"].map(|name| files.read(name));
    let needed = needed
        .into_iter()
        .flatten()
        .collect::<String>()
        .to_lowercase();
    let (name, server, start) = if let Some(folder) = django {
        let start = format!(
            "python manage.py migrate --noinput && exec gunicorn {folder}.wsgi --bind 0.0.0.0:$PORT"
        );
        ("Django", Some("gunicorn"), Some(start))
    } else if let Some(app) = python_app(files, "FastAPI") {
        let start = format!("uvicorn {app} --host 0.0.0.0 --port $PORT");
        ("FastAPI", Some("uvicorn[standard]"), Some(start))
    } else if let Some(app) = python_app(files, "Flask") {
        let start = format!("gunicorn '{app}' --bind 0.0.0.0:$PORT");
        ("Flask", Some("gunicorn"), Some(start))
    } else if let Some(file) = file.filter(|_| needed.contains("streamlit")) {
        let options = "--server.port $PORT --server.address 0.0.0.0 --server.headless true";
        let start = format!("streamlit run {file} {options}");
        ("Streamlit", None, Some(start))
    } else {
        ("Python", None, file.map(|file| format!("python {file}")))
    };
    if let Some(server) = server {
        text += &shell(cache, &format!("{add} '{server}'"));
    }
    if !commands.build.is_empty() {
        text += &shell("RUN", commands.build);
    } else if let Some(folder) = django {
        let settings = files.read(&format!("{folder}/settings.py"));
        if settings.is_some_and(|text| text.contains("STATIC_ROOT")) {
            // It can need variables that only the running app has.
            text += &shell("RUN", "python manage.py collectstatic --noinput || true");
        }
    }
    let start = match commands.start {
        "" => start.ok_or_else(|| no_start("Python"))?,
        start => start.into(),
    };
    text += &shell("CMD", &start);
    Ok(Recipe {
        name: name.into(),
        dockerfile: text,
    })
}

fn php(files: &Files, commands: Commands, env: &Env) -> Recipe {
    let composer = files.read("composer.json");
    let package: Option<Value> = composer.and_then(|text| serde_json::from_str(&text).ok());
    let needs = package.as_ref().map(|package| &package["require"]);
    let mut text = String::new();
    // A website's own styles and scripts, such as with Laravel.
    let assets: Option<Value> = files
        .read("package.json")
        .and_then(|text| serde_json::from_str(&text).ok())
        .filter(|package: &Value| package["scripts"]["build"].is_string());
    if package.is_some() {
        // This image has what Composer needs to download packages.
        text += "FROM composer:2 AS vendor\nWORKDIR /app\nCOPY . .\n";
        text += &shell(
            "RUN --mount=type=cache,target=/tmp/cache",
            "composer install --no-dev --no-interaction --no-scripts --ignore-platform-reqs \
             --optimize-autoloader",
        );
    }
    if let Some(assets) = &assets {
        let build = match commands.build {
            "" => format!("{} run build", packages(files, assets).name),
            build => build.into(),
        };
        let steps = node_steps(files, assets, &build, env, " AS assets");
        // Some assets come from PHP packages.
        text += &if package.is_some() {
            steps.replacen("COPY . .\n", "COPY --from=vendor /app /app\n", 1)
        } else {
            steps
        };
    }
    text += &format!("FROM php:{PHP}-apache\nWORKDIR /var/www/html\n");
    let mut extensions = vec!["pdo_mysql", "mysqli", "bcmath"];
    let is_laravel = needs.is_some_and(|needs| !needs["laravel/framework"].is_null());
    if is_laravel {
        extensions.push("pcntl");
    }
    text += &format!("RUN docker-php-ext-install {}\n", extensions.join(" "));
    // The image already has these.
    let known = [
        "ctype",
        "curl",
        "dom",
        "fileinfo",
        "filter",
        "hash",
        "iconv",
        "json",
        "libxml",
        "mbstring",
        "openssl",
        "pcre",
        "pdo",
        "pdo_sqlite",
        "phar",
        "posix",
        "readline",
        "session",
        "simplexml",
        "sodium",
        "spl",
        "sqlite3",
        "tokenizer",
        "xml",
        "xmlreader",
        "xmlwriter",
        "zlib",
        "opcache",
    ];
    let more: Vec<_> = needs
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|needs| needs.keys())
        .filter_map(|name| name.strip_prefix("ext-"))
        .filter(|name| name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        .filter(|name| !known.contains(name) && !extensions.contains(name))
        .collect();
    if !more.is_empty() {
        text += &format!(
            "COPY --from=mlocati/php-extension-installer /usr/bin/install-php-extensions /usr/local/bin/\n\
             RUN install-php-extensions {}\n",
            more.join(" ")
        );
    }
    let root = if files.has("public/index.php") {
        "/var/www/html/public"
    } else {
        "/var/www/html"
    };
    text += &format!(
        "RUN a2enmod rewrite headers\n\
         COPY <<'EOF' /etc/apache2/sites-available/000-default.conf\n\
         ServerName localhost\n\
         <VirtualHost *:${{PORT}}>\n\
         \tDocumentRoot {root}\n\
         \t<Directory {root}>\n\
         \t\tAllowOverride All\n\
         \t\tRequire all granted\n\
         \t</Directory>\n\
         \t<DirectoryMatch \"/\\.(?!well-known)\">\n\
         \t\tRequire all denied\n\
         \t</DirectoryMatch>\n\
         \t<FilesMatch \"^(\\.|composer\\.|package)\">\n\
         \t\tRequire all denied\n\
         \t</FilesMatch>\n\
         \tErrorLog /dev/stderr\n\
         \tCustomLog /dev/stdout combined\n\
         </VirtualHost>\n\
         EOF\n\
         RUN echo 'Listen ${{PORT}}' > /etc/apache2/ports.conf\n"
    );
    text += if package.is_some() {
        "COPY --from=vendor --chown=www-data:www-data /app /var/www/html\n"
    } else {
        "COPY --chown=www-data:www-data . /var/www/html\n"
    };
    if assets.is_some() {
        text += "COPY --from=assets --chown=www-data:www-data /app/public /var/www/html/public\n";
    } else if !commands.build.is_empty() {
        text += &shell("RUN", commands.build);
    }
    if !commands.start.is_empty() {
        text += &shell("CMD", commands.start);
    }
    Recipe {
        name: if is_laravel { "Laravel" } else { "PHP" }.into(),
        dockerfile: text,
    }
}

fn ruby(files: &Files, commands: Commands) -> Result<Recipe, String> {
    let wanted = files.read(".ruby-version").unwrap_or_default();
    let wanted = wanted.trim().trim_start_matches("ruby-");
    let is_version =
        wanted.contains('.') && wanted.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    let version = if is_version { wanted } else { RUBY };
    let mut text = format!(
        "FROM ruby:{version}\n\
         WORKDIR /app\n\
         ENV RACK_ENV=production RAILS_ENV=production RAILS_LOG_TO_STDOUT=1 RAILS_SERVE_STATIC_FILES=1\n\
         ENV BUNDLE_WITHOUT=development:test\n\
         COPY . .\n\
         RUN bundle install --jobs 4\n"
    );
    let is_rails = files.has("config/application.rb");
    if !commands.build.is_empty() {
        text += &shell("RUN", commands.build);
    } else if is_rails
        && (files.has("app/assets/config/manifest.js") || files.has("config/importmap.rb"))
    {
        text += &shell(
            "RUN",
            "SECRET_KEY_BASE_DUMMY=1 bundle exec rails assets:precompile",
        );
    }
    let start = if !commands.start.is_empty() {
        commands.start.into()
    } else if is_rails {
        "bundle exec rails db:prepare && exec bundle exec rails server -b 0.0.0.0 -p $PORT".into()
    } else if files.has("config.ru") {
        "bundle exec rackup -o 0.0.0.0 -p $PORT".into()
    } else {
        let file = files.first(&["main.rb", "app.rb", "server.rb", "bot.rb"]);
        format!("bundle exec ruby {}", file.ok_or_else(|| no_start("Ruby"))?)
    };
    text += &shell("CMD", &start);
    Ok(Recipe {
        name: if is_rails { "Rails" } else { "Ruby" }.into(),
        dockerfile: text,
    })
}

/// Go and Rust apps with their own build command stay in the image they're built in.
fn compiled(name: &str, image: &str, commands: Commands) -> Result<Recipe, String> {
    if commands.start.is_empty() {
        return Err("With your own build command, also enter a start command.".into());
    }
    Ok(Recipe {
        name: name.into(),
        dockerfile: format!("FROM {image}\nWORKDIR /src\nCOPY . .\n")
            + &shell("RUN", commands.build)
            + &shell("CMD", commands.start),
    })
}

fn go(files: &Files, commands: Commands) -> Result<Recipe, String> {
    if !commands.build.is_empty() {
        return compiled("Go", "golang:1", commands);
    }
    let is_program = |folder: &str| {
        files.list(folder).iter().any(|name| {
            name.ends_with(".go")
                && !name.ends_with("_test.go")
                && files
                    .read(&format!("{folder}/{name}"))
                    .is_some_and(|text| text.lines().any(|line| line.trim() == "package main"))
        })
    };
    let programs = files
        .list("cmd")
        .into_iter()
        .map(|name| format!("cmd/{name}"));
    let folder = [".".to_owned()]
        .into_iter()
        .chain(programs)
        .find(|folder| is_program(folder))
        .filter(|folder| {
            folder
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b))
        })
        .ok_or("The panel found a Go module without a program in it. Add a Dockerfile.")?;
    let start = match commands.start {
        "" => "exec app",
        start => start,
    };
    Ok(Recipe {
        name: "Go".into(),
        dockerfile: format!(
            "FROM golang:1 AS build\n\
             WORKDIR /src\n\
             COPY . .\n\
             RUN --mount=type=cache,target=/go/pkg/mod --mount=type=cache,target=/root/.cache/go-build \
             CGO_ENABLED=0 go build -tags timetzdata -o /app ./{folder}\n\
             FROM alpine:3\n\
             WORKDIR /srv\n\
             COPY --from=build /src /srv\n\
             COPY --from=build /app /usr/local/bin/app\n"
        ) + &shell("CMD", start),
    })
}

fn rust(files: &Files, commands: Commands) -> Result<Recipe, String> {
    if !commands.build.is_empty() {
        return compiled("Rust", "rust:1-trixie", commands);
    }
    let text = files.read("Cargo.toml").unwrap_or_default();
    let name_in = |section: &str| {
        text.lines()
            .map(str::trim)
            .skip_while(|line| *line != section)
            .skip(1)
            .take_while(|line| !line.starts_with('['))
            .find_map(|line| line.strip_prefix("name")?.trim_start().strip_prefix('='))
            .map(|name| name.trim().trim_matches('"'))
    };
    let name = name_in("[[bin]]")
        .or_else(|| name_in("[package]"))
        .filter(|name| {
            name.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        })
        .ok_or(
            "The panel found a Rust workspace but not which program to run. Add a Dockerfile.",
        )?;
    let locked = if files.has("Cargo.lock") {
        " --locked"
    } else {
        ""
    };
    let start = match commands.start {
        "" => "exec app",
        start => start,
    };
    Ok(Recipe {
        name: "Rust".into(),
        dockerfile: format!(
            "FROM rust:1-trixie AS build\n\
             WORKDIR /src\n\
             COPY . .\n\
             RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/src/target \
             cargo build --release{locked} --bin {name} && cp target/release/{name} /app\n\
             FROM buildpack-deps:trixie-curl\n\
             WORKDIR /srv\n\
             COPY --from=build /src /srv\n\
             COPY --from=build /app /usr/local/bin/app\n"
        ) + &shell("CMD", start),
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{Commands, Files, Recipe, write};
    use crate::{auth::random_hex, templates::Env};

    fn recipe(code: &[(&str, &str)], commands: Commands) -> Result<Recipe, String> {
        let name = format!("voltadactyl-recipe-{}", random_hex(8).unwrap());
        let folder = std::env::temp_dir().join(name);
        for (name, text) in code {
            let path = folder.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let env = Env::from([
            ("VITE_API".into(), "https://a.b/\"$x".into()),
            ("SECRET".into(), "s3cret".into()),
        ]);
        let recipe = write(&Files::new(&folder).unwrap(), commands, &env);
        fs::remove_dir_all(folder).unwrap();
        recipe
    }

    #[test]
    fn apps_are_recognized() {
        type Case = (
            &'static [(&'static str, &'static str)],
            &'static str,
            &'static [&'static str],
        );
        let cases: [Case; 15] = [
            (
                &[
                    (
                        "package.json",
                        r#"{"scripts":{"build":"next build","start":"next start"},"dependencies":{"next":"16"},"engines":{"node":">=18"}}"#,
                    ),
                    ("pnpm-lock.yaml", "lockfileVersion: '9.0'\n"),
                ],
                "Next.js",
                &[
                    "FROM node:24\n",
                    "pnpm@10",
                    "pnpm install --frozen-lockfile",
                    "pnpm run build",
                    "pnpm run start",
                ],
            ),
            (
                &[
                    (
                        "package.json",
                        r#"{"scripts":{"build":"vite build","start":"vite"},"devDependencies":{"vite":"7"}}"#,
                    ),
                    (".nvmrc", "v20.1.0"),
                    ("package-lock.json", "{}"),
                ],
                "Vite",
                &[
                    "FROM node:20 AS build",
                    "npm ci",
                    "FROM caddy",
                    "/index.html\n",
                    r#"ENV VITE_API="https://a.b/\"\$x""#,
                ],
            ),
            (
                &[
                    (
                        "package.json",
                        r#"{"main":"bot.js","dependencies":{"discord.js":"14"},"engines":{"node":"^22"}}"#,
                    ),
                    ("bot.js", ""),
                ],
                "Discord bot",
                &["FROM node:22\n", "npm install", "node 'bot.js'"],
            ),
            (
                &[
                    ("requirements.txt", "fastapi"),
                    (
                        "app/main.py",
                        "from fastapi import FastAPI\napi = FastAPI(title='x')",
                    ),
                ],
                "FastAPI",
                &["uvicorn app.main:api"],
            ),
            (
                &[
                    ("requirements.txt", "flask"),
                    ("app.py", "app = flask.Flask(__name__)"),
                    (".python-version", "3.12.4\n"),
                ],
                "Flask",
                &["FROM python:3.12\n", "gunicorn 'app:app'"],
            ),
            (
                &[
                    ("manage.py", ""),
                    ("shop/wsgi.py", ""),
                    ("shop/settings.py", "STATIC_ROOT = 1"),
                    ("requirements.txt", ""),
                ],
                "Django",
                &["gunicorn shop.wsgi", "collectstatic"],
            ),
            (
                &[("pyproject.toml", ""), ("uv.lock", ""), ("main.py", "")],
                "Python",
                &["uv sync --frozen", "python main.py"],
            ),
            (
                &[
                    ("Procfile", "release: x\nweb: python serve.py\n"),
                    ("requirements.txt", ""),
                ],
                "Python",
                &["\"python serve.py\""],
            ),
            (
                &[("index.php", "")],
                "PHP",
                &["php:8.4-apache", "DocumentRoot /var/www/html\n"],
            ),
            (
                &[
                    (
                        "composer.json",
                        r#"{"require":{"laravel/framework":"12","ext-redis":"*","ext-json":"*"}}"#,
                    ),
                    ("public/index.php", ""),
                    ("package.json", r#"{"scripts":{"build":"vite build"}}"#),
                ],
                "Laravel",
                &[
                    "composer install",
                    "install-php-extensions redis\n",
                    "DocumentRoot /var/www/html/public\n",
                    "AS assets",
                ],
            ),
            (
                &[
                    ("go.mod", ""),
                    ("lib.go", "package lib"),
                    ("cmd/server/main.go", "package main"),
                ],
                "Go",
                &["-o /app ./cmd/server"],
            ),
            (
                &[("Cargo.toml", "[package]\nname = \"api\"\n")],
                "Rust",
                &["--bin api "],
            ),
            (
                &[
                    ("Gemfile", ""),
                    ("config.ru", ""),
                    (".ruby-version", "3.3.1"),
                ],
                "Ruby",
                &["FROM ruby:3.3.1\n", "rackup"],
            ),
            (
                &[("index.html", "")],
                "website",
                &["COPY ./ /site", "{path}/index.html\n"],
            ),
            (&[("bot.py", "")], "Python", &["python bot.py"]),
        ];
        for (code, name, parts) in cases {
            let recipe = recipe(code, Commands::default()).unwrap();
            assert_eq!(recipe.name, name, "{}", recipe.dockerfile);
            for part in parts {
                assert!(
                    recipe.dockerfile.contains(part),
                    "{part}\n{}",
                    recipe.dockerfile
                );
            }
            assert!(!recipe.dockerfile.contains("s3cret"));
        }
        assert!(recipe(&[("notes.txt", "")], Commands::default()).is_err());
        assert!(recipe(&[("package.json", "{}")], Commands::default()).is_err());
    }

    #[test]
    fn own_commands_come_first() {
        let commands = Commands {
            build: "make \"all\"",
            start: "./run",
        };
        let package = r#"{"scripts":{"build":"vite build"}}"#;
        let recipe = recipe(&[("package.json", package)], commands).unwrap();
        assert!(
            recipe
                .dockerfile
                .contains(r#"RUN ["sh","-c","make \"all\""]"#)
        );
        assert!(
            recipe
                .dockerfile
                .ends_with("CMD [\"sh\",\"-c\",\"./run\"]\n")
        );
    }

    #[test]
    fn links_out_of_the_code_do_not_work() {
        let folder = std::env::temp_dir().join(format!("voltadactyl-{}", random_hex(8).unwrap()));
        fs::create_dir(&folder).unwrap();
        std::os::unix::fs::symlink("/etc/hostname", folder.join("Procfile")).unwrap();
        assert!(Files::new(&folder).unwrap().read("Procfile").is_none());
        fs::remove_dir_all(folder).unwrap();
    }
}
