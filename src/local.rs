// busca en esta máquina una carpeta de proyecto por su nombre (jotahbook, jotahcli)
// en orden: la carpeta actual o una de sus padres si se llama así, esa carpeta dentro de la actual y de su padre,
// y dentro de las carpetas habituales de proyectos del usuario (~/Projects, ~/dev, ~/Documents/GitHub...)
use std::env;
use std::path::{Path, PathBuf};

const PROJECT_DIRS: [&str; 12] = [
    "Projects", "projects", "Proyectos", "proyectos", "dev", "code", "repos", "src", "Documents/GitHub", "Documents/Projects", "source/repos", "Desktop",
];

fn named(dir: &Path, name: &str) -> bool {
    dir.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name))
}

// las carpetas donde puede estar, en orden y sin repetir
pub fn candidates(name: &str) -> Vec<PathBuf> {
    let mut list = Vec::new();
    if let Ok(cwd) = env::current_dir() {
        list.extend(cwd.ancestors().filter(|dir| named(dir, name)).map(Path::to_path_buf));
        list.push(cwd.join(name));
        if let Some(parent) = cwd.parent() {
            list.push(parent.join(name));
        }
    }
    let home = crate::home();
    if !home.as_os_str().is_empty() {
        list.extend(PROJECT_DIRS.iter().map(|dir| home.join(dir).join(name)));
        list.push(home.join(name));
    }
    let mut seen = Vec::new();
    list.retain(|dir| {
        let key = dir.to_string_lossy().to_lowercase();
        if seen.contains(&key) { false } else { seen.push(key); true }
    });
    list
}

pub fn find(name: &str, valid: fn(&Path) -> bool) -> Option<PathBuf> {
    candidates(name).into_iter().find(|dir| valid(dir))
}

// la carpeta de proyectos donde clonar uno que no está: ~/Projects
pub fn projects_dir() -> PathBuf {
    crate::home().join(PROJECT_DIRS[0])
}
