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

// tu carpeta de proyectos: la primera de PROJECT_DIRS que exista en tu home (sin el escritorio), donde abre jotah code
pub fn projects() -> Option<PathBuf> {
    projects_in(&crate::home())
}

// sin un home de verdad (relativo, o / como en algunos contenedores, donde dev sería /dev) no hay carpeta de proyectos.
// en macos no se mira adentro de Documents: listarla puede hacer que el sistema pida permiso
fn projects_in(home: &Path) -> Option<PathBuf> {
    if !home.is_absolute() || home.parent().is_none() {
        return None;
    }
    PROJECT_DIRS
        .iter()
        .filter(|dir| **dir != "Desktop" && !(cfg!(target_os = "macos") && dir.starts_with("Documents/")))
        .find_map(|dir| dir.split('/').try_fold(home.to_path_buf(), |path, part| real_child(&path, part)))
}

// la carpeta de dir que se llama name, con el nombre como está en el disco: en macos ~/Projects también abre ~/projects,
// pero arriba tiene que verse como se llama de verdad
fn real_child(dir: &Path, name: &str) -> Option<PathBuf> {
    let names: Vec<std::ffi::OsString> = std::fs::read_dir(dir).ok()?.flatten().map(|entry| entry.file_name()).collect();
    let exact = names.iter().filter(|found| found.to_str() == Some(name));
    let similar = names.iter().filter(|found| found.to_str().is_some_and(|found| found != name && found.eq_ignore_ascii_case(name)));
    exact.chain(similar).map(|found| dir.join(found)).find(|path| path.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_projects_folder() {
        let home = crate::TempDir::new("local-test");
        std::fs::create_dir_all(home.join("Desktop")).unwrap();
        assert_eq!(projects_in(&home), None);
        std::fs::create_dir_all(home.join("dev")).unwrap();
        assert_eq!(projects_in(&home), Some(home.join("dev")));
        // projects va antes que dev, y se ve con su nombre real aunque la lista diga Projects primero
        std::fs::create_dir_all(home.join("projects")).unwrap();
        assert_eq!(projects_in(&home), Some(home.join("projects")));
        // sin un home de verdad no hay carpeta de proyectos (con home en / sería /dev)
        assert_eq!(projects_in(Path::new("relativa")), None);
        assert_eq!(projects_in(Path::new("/")), None);
    }
}

