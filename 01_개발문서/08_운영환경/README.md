# 환경과 운영

| 하려는 작업 | 시작할 곳 |
| --- | --- |
| 네이티브 Windows Preview 빌드·시험·설치 | [빌드 명령과 도구 체인](../../Code/README.md#windows-네이티브-preview-빌드), [개발 PC의 Setup 설치·재설치 결과](../07_검증/441_Windows_네이티브_빌드_시험.md#네이티브-windows-setup-생성과-실행) |
| 네이티브 브랜치 개발 재개 | [브랜치 준비](../09_개발계획/08_새채팅_개발인계.md), [다음 작업 순서](../09_개발계획/07_현행버전_완료후_리팩토링.md#지금-이어갈-작업) |
| 공개 R1 설치·업데이트·제거 | [Windows 설치 프로그램](05_윈도우_내부검증_배포.md), [RC10의 검수 범위](06_내부검증_지원범위와_미결.md) |
| 기존 Windows 시제품 재현 | [SDL3 비교 시제품 빌드와 실행](https://github.com/EIDOSDATA/TraceWave-Studio/blob/23e6967926cb3c1ead1f361d7d89051861f93f3a/Code/ui/prototype/README.md) |
| RC10 및 SDL의 기존 Python 서비스와 CAD 재현 | [Python 개발 환경](01_파이썬_개발환경.md), [재부팅 후 개발 재개](04_재부팅후_개발재개.md) |
| 과거 Linux 해석 재현 또는 WSL2 환경 복원 | [Linux 서비스와 openEMS](03_리눅스_개발환경.md), [WSL2 환경](02_리눅스하위시스템_개발환경.md) |

개발 PC에서는 Python 명령을 찾을 수 없는 PATH로 네이티브 빌드와 설치를 시험했다. 남은 Python 도구를 이식한 뒤 깨끗한 환경에서 다시 빌드하고, 별도 Windows PC에서 설치와 서명을 검수한다. [설치 후보 수용 절차](05_윈도우_내부검증_배포.md#gpui-설치-후보에서-새로-확인할-항목)

[전체 문서](../README.md)
