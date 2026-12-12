//! @brief 저장된 검증 프로젝트를 원본에 쓰지 않고 임시 폴더에서 열 수 있도록 복사한다.

use std::fs;
use std::path::Path;

/// @brief 잠금과 링크를 제외한 보존 사본을 임시 위치에 복사한다.
pub(super) fn copy_project(source: &Path, target: &Path)
{
    fs::create_dir(target).unwrap();
    for entry in fs::read_dir(source).unwrap()
    {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        let destination = target.join(entry.file_name());
        if kind.is_dir()
        {
            copy_project(&entry.path(), &destination);
        }
        else if kind.is_file() && entry.file_name() != ".write.lock"
        {
            fs::copy(entry.path(), destination).unwrap();
        }
    }
}

/// @brief 지정한 검수본의 상태 파일을 대조한 후 같은 폴더명의 독립 사본만 연다.
pub(super) fn open_copy(environment: &str, base: &Path, name: &str, digest: &str) -> crate::Project
{
    let source = std::path::PathBuf::from(std::env::var_os(environment).unwrap()).join(name);
    assert_eq!(crate::canonical::sha256(&fs::read(source.join("state.json")).unwrap()), digest);
    let path = base.join(name);
    copy_project(&source, &path);
    crate::Project::open(&path).unwrap()
}
