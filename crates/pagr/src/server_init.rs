//! `pagr server init`: write a ready-to-run pagr server folder.
//!
//! Asks for the domain, optional SMTP (needed for open sign-up) and optional
//! Cloudflare Turnstile keys, generates every secret, and uses Docker to make
//! the account service's keys and Synapse's signing key.

use anyhow::{Context, Result, bail};
use rand::Rng;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

const MAS_IMAGE: &str = "ghcr.io/element-hq/matrix-authentication-service:1.30.0";
const SYNAPSE_IMAGE: &str = "ghcr.io/element-hq/synapse:v1.166.0";

const T_COMPOSE: &str = include_str!("../templates/server/compose.yml");
const T_CADDY: &str = include_str!("../templates/server/Caddyfile");
const T_HOMESERVER: &str = include_str!("../templates/server/homeserver.yaml");
const T_MAS: &str = include_str!("../templates/server/mas.yaml");
const T_PG: &str = include_str!("../templates/server/postgres-init.sql");
const T_BACKUP: &str = include_str!("../templates/server/backup.sh");

pub const USAGE: &str = "\
usage: pagr server init [--dir <folder>] [--domain <domain>] [--yes] [--no-docker]

  --dir        where to write the server (default: ./pagr-server)
  --domain     your server's domain, e.g. chat.example.com
  --yes        don't ask; no email and no captcha (sign-up closed, you add people)
  --no-docker  skip key generation (for testing the templates)";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Answers {
    pub domain: String,
    pub smtp: Option<Smtp>,
    pub turnstile: Option<(String, String)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Smtp {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
}

/// Lowercase letters, digits, dots and dashes, with at least one dot.
pub fn valid_domain(d: &str) -> bool {
    d.contains('.')
        && !d.starts_with(['.', '-'])
        && !d.ends_with(['.', '-'])
        && d.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-')
}

fn secret() -> String {
    let bytes: [u8; 24] = rand::rng().random();
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Every file of the server folder, rendered. Paths are relative.
pub fn render(a: &Answers) -> Vec<(&'static str, String, bool)> {
    let (pg, syn_db, mas_db, mas_secret) = (secret(), secret(), secret(), secret());
    let email = match &a.smtp {
        Some(s) => format!(
            "email:\n  from: '\"pagr\" <noreply@{d}>'\n  reply_to: '\"pagr\" <noreply@{d}>'\n  transport: smtp\n  mode: starttls\n  hostname: \"{}\"\n  port: {}\n  username: \"{}\"\n  password: \"{}\"",
            s.host,
            s.port,
            s.user,
            s.password,
            d = a.domain
        ),
        None => format!(
            "email:\n  from: '\"pagr\" <noreply@{d}>'\n  reply_to: '\"pagr\" <noreply@{d}>'\n  transport: blackhole",
            d = a.domain
        ),
    };
    let captcha = match &a.turnstile {
        Some((site, secret)) => format!(
            "captcha:\n  service: cloudflare_turnstile\n  site_key: \"{site}\"\n  secret_key: \"{secret}\""
        ),
        None => String::new(),
    };
    let fill = |t: &str| {
        t.replace("{{DOMAIN}}", &a.domain)
            .replace("{{PG_PASSWORD}}", &pg)
            .replace("{{SYNAPSE_DB_PASSWORD}}", &syn_db)
            .replace("{{MAS_DB_PASSWORD}}", &mas_db)
            .replace("{{MAS_SECRET}}", &mas_secret)
            .replace("{{EMAIL}}", &email)
            .replace("{{CAPTCHA}}", &captcha)
            // Open sign-up only when we can send verification email.
            .replace(
                "{{OPEN_SIGNUP}}",
                if a.smtp.is_some() { "true" } else { "false" },
            )
    };
    // (path, contents, holds secrets)
    vec![
        ("compose.yml", fill(T_COMPOSE), true),
        ("Caddyfile", fill(T_CADDY), false),
        ("synapse/homeserver.yaml", fill(T_HOMESERVER), true),
        ("mas/config.yaml", fill(T_MAS), true),
        ("postgres-init.sql", fill(T_PG), true),
        ("backup.sh", T_BACKUP.to_owned(), false),
    ]
}

fn ask(input: &mut impl BufRead, prompt: &str) -> Result<String> {
    print!("{prompt}");
    std::io::stdout().flush()?;
    let mut line = String::new();
    input.read_line(&mut line)?;
    Ok(line.trim().to_owned())
}

fn interview(input: &mut impl BufRead, domain: Option<String>, yes: bool) -> Result<Answers> {
    let domain = match domain {
        Some(d) => d,
        None if yes => bail!("--yes needs --domain"),
        None => ask(input, "Domain for your server (e.g. chat.example.com): ")?,
    }
    .to_lowercase();
    if !valid_domain(&domain) {
        bail!("{domain:?} doesn't look like a domain");
    }
    if yes {
        return Ok(Answers {
            domain,
            smtp: None,
            turnstile: None,
        });
    }
    println!();
    println!("Email lets people sign up on their own (they confirm a code).");
    println!("Without it, sign-up stays closed and you add people yourself.");
    let smtp = match ask(input, "SMTP host (empty to skip): ")? {
        h if h.is_empty() => None,
        host => {
            let port = ask(input, "SMTP port [587]: ")?.parse().unwrap_or(587);
            let user = ask(input, "SMTP username: ")?;
            let password = ask(input, "SMTP password: ")?;
            Some(Smtp {
                host,
                port,
                user,
                password,
            })
        }
    };
    let turnstile = if smtp.is_some() {
        println!();
        println!("Cloudflare Turnstile keeps bots out of sign-up (free at dash.cloudflare.com).");
        match ask(input, "Turnstile site key (empty to skip): ")? {
            s if s.is_empty() => None,
            site => Some((site, ask(input, "Turnstile secret key: ")?)),
        }
    } else {
        None
    };
    Ok(Answers {
        domain,
        smtp,
        turnstile,
    })
}

fn write(dir: &Path, path: &str, contents: &str, private: bool) -> Result<()> {
    let p = dir.join(path);
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&p, contents).with_context(|| format!("writing {}", p.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if path.ends_with(".sh") {
            0o755
        } else if private {
            0o600
        } else {
            0o644
        };
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode))?;
    }
    Ok(())
}

fn docker(args: &[&str]) -> Result<std::process::Output> {
    let out = Command::new("docker")
        .args(args)
        .output()
        .context("docker isn't installed or isn't running")?;
    if !out.status.success() {
        bail!(
            "docker {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    Ok(out)
}

/// MAS signing and encryption keys, and Synapse's signing key + log config.
fn make_keys(dir: &Path, domain: &str) -> Result<()> {
    let generated =
        String::from_utf8(docker(&["run", "--rm", MAS_IMAGE, "config", "generate"])?.stdout)?;
    let mut secrets = String::new();
    let mut on = false;
    for line in generated.lines() {
        if line.starts_with("secrets:") {
            on = true;
        } else if on && !line.starts_with(' ') && !line.starts_with('-') && !line.is_empty() {
            break;
        }
        if on {
            secrets.push_str(line);
            secrets.push('\n');
        }
    }
    if secrets.is_empty() {
        bail!("couldn't generate the account service's keys");
    }
    let mas = dir.join("mas/config.yaml");
    let mut cfg = std::fs::read_to_string(&mas)?;
    cfg.push_str(&secrets);
    write(dir, "mas/config.yaml", &cfg, true)?;

    let data = std::fs::canonicalize(dir.join("synapse"))?;
    docker(&[
        "run",
        "--rm",
        "-v",
        &format!("{}:/data", data.display()),
        "-e",
        &format!("SYNAPSE_SERVER_NAME={domain}"),
        "-e",
        "SYNAPSE_REPORT_STATS=no",
        SYNAPSE_IMAGE,
        "generate",
    ])?;
    Ok(())
}

pub fn run(args: &[String]) -> Result<()> {
    let mut dir = PathBuf::from("pagr-server");
    let mut domain = None;
    let (mut yes, mut no_docker) = (false, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--dir" => dir = it.next().context("--dir needs a value")?.into(),
            "--domain" => domain = Some(it.next().context("--domain needs a value")?.clone()),
            "--yes" => yes = true,
            "--no-docker" => no_docker = true,
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            other => bail!("unknown argument: {other}\n\n{USAGE}"),
        }
    }
    if dir.exists() && std::fs::read_dir(&dir)?.next().is_some() {
        bail!(
            "{} already exists and isn't empty; pick another --dir",
            dir.display()
        );
    }

    let answers = interview(&mut std::io::stdin().lock(), domain, yes)?;
    for (path, contents, private) in render(&answers) {
        write(&dir, path, &contents, private)?;
    }
    if !no_docker {
        println!("\nMaking keys (pulls two images the first time)…");
        make_keys(&dir, &answers.domain)?;
    }

    let d = &answers.domain;
    println!(
        "\n✶ pagr server written to {dir}\n\n\
         1. DNS: point {d} and account.{d} at this machine (A/AAAA records).\n\
         2. Open ports 80 and 443.\n\
         3. Start it:   cd {dir} && docker compose up -d\n\
         4. Make your account:\n   \
            docker compose run --rm mas manage register-user --admin <name>\n\
         5. Log in:     pagr  →  SERVER {d}  →  LOG IN\n\
         6. Nightly backups: see the top of backup.sh\n\n\
         Sign-up is {signup}.",
        dir = dir.display(),
        signup = if answers.smtp.is_some() {
            format!("open at https://account.{d}/register")
        } else {
            "closed: add people with step 4".to_owned()
        }
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domains() {
        assert!(valid_domain("chat.example.com"));
        assert!(!valid_domain("localhost"));
        assert!(!valid_domain("Chat.Example.com"));
        assert!(!valid_domain("chat example.com"));
        assert!(!valid_domain("-x.com"));
    }

    #[test]
    fn closed_signup_without_email() {
        let files = render(&Answers {
            domain: "chat.example.com".into(),
            smtp: None,
            turnstile: None,
        });
        let mas = &files.iter().find(|f| f.0 == "mas/config.yaml").unwrap().1;
        assert!(mas.contains("password_registration_enabled: false"));
        assert!(mas.contains("transport: blackhole"));
        assert!(!mas.contains("captcha"));
        for (path, contents, _) in &files {
            assert!(
                !contents.contains("{{"),
                "{path} has an unfilled placeholder"
            );
        }
    }

    #[test]
    fn open_signup_with_email_and_captcha() {
        let files = render(&Answers {
            domain: "chat.example.com".into(),
            smtp: Some(Smtp {
                host: "smtp.x.com".into(),
                port: 587,
                user: "u".into(),
                password: "p".into(),
            }),
            turnstile: Some(("site".into(), "sec".into())),
        });
        let mas = &files.iter().find(|f| f.0 == "mas/config.yaml").unwrap().1;
        assert!(mas.contains("password_registration_enabled: true"));
        assert!(mas.contains("transport: smtp"));
        assert!(mas.contains("service: cloudflare_turnstile"));
    }

    #[test]
    fn secrets_differ_between_servers_and_match_within_one() {
        let a = render(&Answers {
            domain: "a.example.com".into(),
            ..Default::default()
        });
        let b = render(&Answers {
            domain: "a.example.com".into(),
            ..Default::default()
        });
        assert_ne!(a[0].1, b[0].1);
        let pw = |files: &Vec<(&str, String, bool)>, path: &str, marker: &str| {
            let s = &files.iter().find(|f| f.0 == path).unwrap().1;
            let i = s.find(marker).unwrap() + marker.len();
            s[i..i + 48].to_owned()
        };
        // The Synapse DB password is the same in Postgres's init and Synapse's config.
        assert_eq!(
            pw(
                &a,
                "postgres-init.sql",
                "CREATE USER synapse WITH PASSWORD '"
            ),
            pw(&a, "synapse/homeserver.yaml", "password: \"")
        );
    }
}
