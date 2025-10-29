use anyhow::{Result, anyhow};
use clap::{Arg, Command};
use console::style;
// use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command as StdCommand;
use std::{env, fs};
use url::Url;

#[derive(Debug)]
struct Config {
    cache_dir: PathBuf,
    verbose: bool,
}

impl Config {
    fn from_args(matches: &clap::ArgMatches) -> Result<Self> {
        let cache_dir = if let Some(c) = matches.get_one::<String>("cache_dir") {
            Self::validate_cache_dir(PathBuf::from(c))?
        } else if let Ok(env_val) = env::var("PIT_CACHE_DIR") {
            Self::validate_cache_dir(PathBuf::from(env_val))?
        } else {
            dirs::cache_dir()
                .map(|base| base.join("pit"))
                .ok_or_else(|| anyhow!("Failed to get system cache directory."))?
        };

        let verbose = matches.get_flag("verbose");
        Ok(Config { cache_dir, verbose })
    }

    fn validate_cache_dir(cache_dir: PathBuf) -> Result<PathBuf> {
        fs::create_dir_all(&cache_dir)?;
        let test_file = cache_dir.join(".test");
        fs::write(&test_file, "test")
            .map_err(|e| anyhow!("Cannot write to cache dir '{}': {}", cache_dir.display(), e))?;
        fs::remove_file(&test_file).map_err(|e| {
            anyhow!(
                "Cannot remove test file in cache dir '{}': {}",
                cache_dir.display(),
                e
            )
        })?;
        Ok(cache_dir)
    }
}

#[derive(Debug)]
struct GitRepo {
    user_name: String,
    repo_name: String,
    repo_url: String,
    resource_path: String,
    branch: String,
    destination: String,
}

impl GitRepo {
    fn from_args(matches: &clap::ArgMatches) -> Result<Self> {
        let input = matches
            .get_one::<String>("input")
            .ok_or_else(|| anyhow!("Repository URL or shorthand is required for this operation."))?
            .to_string();
        let (user_name, repo_name, repo_url, resource_path) = parse_url_or_path(input)?;

        let branch = if let Some(b) = matches.get_one::<String>("branch") {
            b.to_string()
        } else {
            detect_default_brach(repo_url.clone()).unwrap_or_else(|| "main".to_string())
        };

        let destination = matches
            .get_one::<String>("destination")
            .unwrap()
            .to_string();

        Ok(GitRepo {
            user_name,
            repo_name,
            repo_url,
            resource_path,
            branch,
            destination,
        })
    }

    fn cache_path(&self, config: &Config) -> Result<PathBuf> {
        let cache_dir = config.cache_dir.join(&self.user_name).join(&self.repo_name);
        fs::create_dir_all(&cache_dir)?;
        Ok(cache_dir)
    }

    fn is_whole_repo(&self) -> bool {
        self.resource_path.is_empty()
    }

    fn prepare(&self, config: &Config) -> Result<()> {
        let cache_path = self.cache_path(config)?;
        let repo_exists = cache_path.join(".git").exists();

        if repo_exists {
            self.update_existing_repo(&cache_path, config.verbose)?;
        } else if self.is_whole_repo() {
            self.clone_full_repo(&cache_path, config.verbose)?;
        } else {
            self.clone_sparse_repo(&cache_path, config.verbose)?;
        }
        Ok(())
    }

    fn clone_full_repo(&self, cache_path: &Path, verbose: bool) -> Result<()> {
        run_git(
            &[
                "clone",
                &self.repo_url,
                cache_path.to_str().unwrap(),
                "--branch",
                &self.branch,
            ],
            None,
            verbose,
        )
    }

    fn clone_sparse_repo(&self, cache_path: &Path, verbose: bool) -> Result<()> {
        run_git(&["init"], Some(cache_path), verbose)?;
        run_git_in_dir(
            &["remote", "add", "origin", &self.repo_url],
            cache_path,
            verbose,
        )?;
        run_git_in_dir(
            &["config", "core.sparseCheckout", "true"],
            cache_path,
            verbose,
        )?;

        let sparse_checkout_file = cache_path.join(".git/info/sparse-checkout");
        fs::write(sparse_checkout_file, format!("{}\n", self.resource_path))
            .map_err(|e| anyhow!("Failed to write sparse-checkout file: {}", e))?;

        run_git_in_dir(&["pull", "origin", &self.branch], cache_path, verbose)?;
        Ok(())
    }

    fn update_existing_repo(&self, cache_path: &Path, verbose: bool) -> Result<()> {
        if !cache_path.join(".git").exists() {
            return Err(anyhow!(
                "Repository does not exist at: {}",
                cache_path.display()
            ));
        }
        if !self.is_whole_repo() {
            run_git(
                &["sparse-checkout", "init", "--cone"],
                Some(cache_path),
                verbose,
            )
            .or_else(|_| run_git(&["sparse-checkout", "init"], Some(cache_path), verbose))?;
            run_git(
                &["sparse-checkout", "set", &self.resource_path],
                Some(cache_path),
                verbose,
            )?;
        }

        run_git_in_dir(&["fetch", "origin"], cache_path, verbose)?;
        run_git_in_dir(&["switch", &self.branch], cache_path, verbose)?;
        run_git_in_dir(
            &["reset", "--hard", &format!("origin/{}", self.branch)],
            cache_path,
            verbose,
        )?;
        Ok(())
    }
}

fn run_git(args: &[&str], dir: Option<&Path>, verbose: bool) -> Result<()> {
    if let Some(path) = dir {
        run_git_in_dir(args, path, verbose)
    } else {
        if verbose {
            println!("git {}", args.join(" "));
        }
        let output = StdCommand::new("git").args(args).output()?;

        if !output.status.success() {
            let error_msg = String::from_utf8_lossy(&output.stderr);
            return Err(anyhow!(
                "Git command 'git {}' failed: {}",
                args.join(" "),
                error_msg
            ));
        }
        Ok(())
    }
}

fn run_git_in_dir(args: &[&str], dir: &Path, verbose: bool) -> Result<()> {
    if verbose {
        println!("in {}: git {}", dir.display(), args.join(" "));
    }

    let output = StdCommand::new("git")
        .current_dir(dir)
        .args(args)
        .output()?;

    if !output.status.success() {
        let error_msg = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow!(
            "Git command 'git {}' failed in {}: {}",
            args.join(" "),
            dir.display(),
            error_msg
        ));
    }
    Ok(())
}

fn extract_branch_from_symref(output: &str) -> Option<String> {
    for line in output.lines() {
        if line.starts_with("ref: refs/heads/") && line.contains("HEAD") {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 {
                let ref_part = parts[1];
                if let Some(branch) = ref_part.strip_prefix("refs/heads/") {
                    return Some(branch.to_string());
                }
            }
        }
    }
    None
}

fn detect_default_brach(repo_url: String) -> Option<String> {
    let output = StdCommand::new("git")
        .args(["ls-remote", "--symref", &repo_url, "HEAD"])
        .output()
        .ok()?;

    if output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        if let Some(branch) = extract_branch_from_symref(&stdout) {
            return Some(branch);
        }
    }
    None
}

fn extract_params(domain: Option<&str>, path: &str) -> Result<(String, String, String, String)> {
    let domain_str = domain.unwrap_or("github.com");
    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();

    if parts.len() < 2 {
        return Err(anyhow!(
            "Invalid shorthand format: expected username/repo[/folder]"
        ));
    }

    let user_name = parts[0].to_string();
    let repo_name = parts[1].to_string();
    let repo_url = format!("https://{}/{}/{}.git", domain_str, user_name, repo_name);

    let resource_path = if parts.len() > 2 {
        parts[2..].join("/")
    } else {
        "".to_string()
    };
    Ok((user_name, repo_name, repo_url, resource_path))
}

fn parse_url_or_path(input: String) -> Result<(String, String, String, String)> {
    if input.starts_with("https://") {
        let url = Url::parse(&input).map_err(|e| anyhow!("Invalid URL: {}", e))?;
        let domain = url.domain().ok_or_else(|| anyhow!("URL has no domain"))?;
        let path = url.path();
        extract_params(Some(domain), path)
    } else {
        extract_params(None, &input)
    }
}

fn copy_dir_all(src: &Path, dst: &Path) -> Result<()> {
    if !src.exists() {
        return Err(anyhow!(
            "Source directory does not exist: {}",
            src.display()
        ));
    }
    if !src.is_dir() {
        return Err(anyhow!("Source path is not a directory: {}", src.display()));
    }

    fs::create_dir_all(dst)
        .map_err(|e| anyhow!("Failed to create directory {}: {}", dst.display(), e))?;

    for entry in fs::read_dir(src)
        .map_err(|e| anyhow!("Failed to read directory {}: {}", src.display(), e))?
    {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if file_type.is_dir() && entry.file_name() == ".git" {
            continue;
        }

        let dst_path = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_all(&entry.path(), &dst_path)?;
        } else {
            fs::copy(entry.path(), &dst_path)
                .map_err(|e| anyhow!("Failed to copy {}: {}", entry.path().display(), e))?;
        }
    }
    Ok(())
}

// fn list_local_cache(config: &Config) -> Result<()> {
//     println!("{}", style("Local Cache:").bold());
//     let cache_dir = &config.cache_dir;
//     if !cache_dir.exists() {
//         println!("Cache directory not found.");
//         return Ok(());
//     }

//     for user_entry in fs::read_dir(cache_dir)? {
//         let user_entry = user_entry?;
//         if user_entry.file_type()?.is_dir() {
//             let user_name = user_entry.file_name().into_string().unwrap_or_default();
//             let value = style(user_name);
//             for repo_entry in fs::read_dir(user_entry.path())? {
//                 let repo_entry = repo_entry?;
//                 if repo_entry.file_type()?.is_dir() {
//                     let repo_name = repo_entry.file_name().into_string().unwrap_or_default();
//                     let repo_path = repo_entry.path();
//                     print!("  {}/{}: ", value.clone().cyan(), style(repo_name).yellow());

//                     // Use git ls-tree to list top-level directories
//                     if let Ok(output) = StdCommand::new("git")
//                         .args(["ls-tree", "-d", "--name-only", "HEAD"])
//                         .current_dir(&repo_path)
//                         .output()
//                     {
//                         if output.status.success() {
//                             let folders = String::from_utf8_lossy(&output.stdout);
//                             let folder_list: Vec<&str> = folders.trim().split('\n').collect();
//                             if folder_list.is_empty()
//                                 || (folder_list.len() == 1 && folder_list[0].is_empty())
//                             {
//                                 println!("{}", style("(no top-level folders)").dim());
//                             } else {
//                                 println!("{}", folder_list.join("\n "));
//                             }
//                         } else {
//                             println!("{}", style("(not a valid git repo)").red());
//                         }
//                     } else {
//                         println!("{}", style("(git command failed)").red());
//                     }
//                 }
//             }
//         }
//     }
//     Ok(())
// }

// fn delete_cache(repo: &GitRepo, config: &Config) -> Result<()> {
//     let cache_path = config.cache_dir.join(&repo.user_name).join(&repo.repo_name);

//     if !cache_path.exists() {
//         println!(
//             "{}",
//             style("Cache for this repository does not exist.").yellow()
//         );
//         return Ok(());
//     }

//     print!(
//         "Are you sure you want to delete the cache at '{}'? [y/N] ",
//         cache_path.display()
//     );
//     io::stdout().flush()?;

//     let mut input = String::new();
//     io::stdin().read_line(&mut input)?;

//     if input.trim().eq_ignore_ascii_case("y") {
//         fs::remove_dir_all(&cache_path)?;
//         println!(
//             "{} {}",
//             style("✓").green(),
//             style("Cache deleted successfully.").bold()
//         );
//     } else {
//         println!("{}", style("Deletion cancelled.").dim());
//     }

//     Ok(())
// }

struct Pit;
impl Pit {
    fn run(repo: &GitRepo, config: &Config) -> Result<()> {
        repo.prepare(config)?;

        let cache_repo_path = repo.cache_path(config)?;
        let source_path = if repo.is_whole_repo() {
            &cache_repo_path
        } else {
            &cache_repo_path.join(&repo.resource_path)
        };

        copy_dir_all(source_path, Path::new(&repo.destination))?;

        println!();
        println!(
            "{} {}",
            style("✓").green(),
            style("Download completed successfully!").bold()
        );
        Ok(())
    }
}

fn main() -> Result<()> {
    let matches = Command::new("pit")
        .version("0.1.0")
        .about("A tool to download specific folders from git repositories.")
        .arg_required_else_help(true)
        .arg(
            Arg::new("input")
                .help("Repository URL or shorthand (e.g., owner/repo[/path])")
                // .required_unless_present_any(["list_local", "delete_cache"])
                .index(1),
        )
        .arg(
            Arg::new("destination")
                .help("Output directory (default: current directory)")
                .default_value(".")
                .index(2),
        )
        .arg(
            Arg::new("branch")
                .short('b')
                .long("branch")
                .help("Branch name"),
        )
        .arg(
            Arg::new("cache_dir")
                .short('c')
                .long("cache_dir")
                .help("Custom cache directory"),
        )
        .arg(
            Arg::new("verbose")
                .short('v')
                .long("verbose")
                .help("Verbose output")
                .action(clap::ArgAction::SetTrue),
        )
        // .arg(
        //     Arg::new("list_local")
        //         .short('l')
        //         .long("list-local")
        //         .help("List all repositories in the local cache")
        //         .action(clap::ArgAction::SetTrue)
        //         .conflicts_with_all(["delete_cache"]),
        // )
        // .arg(
        //     Arg::new("delete_cache")
        //         .short('d')
        //         .long("delete-cache")
        //         .help("Delete the local cache for the specified repository")
        //         .action(clap::ArgAction::SetTrue)
        //         .requires("input")
        //         .conflicts_with_all(["list_local"]),
        // )
        .get_matches();

    let config = Config::from_args(&matches)?;

    // if matches.get_flag("list_local") {
    //     list_local_cache(&config)?;
    //     return Ok(());
    // }

    // if matches.get_flag("delete_cache") {
    //     let repo = GitRepo::from_args(&matches)?;
    //     delete_cache(&repo, &config)?;
    //     return Ok(());
    // }

    let repo = GitRepo::from_args(&matches)?;
    Pit::run(&repo, &config)?;

    Ok(())
}
