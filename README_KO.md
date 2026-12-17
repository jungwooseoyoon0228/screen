# SynqX 한국어판 (Korean)

iPhone 무선 화면 미러링(AirPlay)과 Android 화면 미러링을 Windows 10/11에서 한국어로 쓰는 버전입니다.
원본 [eeemyn/SynqX](https://github.com/eeemyn/SynqX) (GPL-3.0)를 기반으로 UI 전체를 한국어로 번역하고,
설치 프로그램에 한국어를 추가했습니다. 라이선스와 저작권 고지는 원본 그대로 유지합니다.

## 무엇이 바뀌었나

- **한국어 UI 전체 번역** — 실행/연결 안내, 초기 설정 가이드(네트워크 '개인' 설정·방화벽 안내·iPhone 연결),
  설정 메뉴와 선택지, 키보드 단축키 목록, 버튼 툴팁, 상태/오류 메시지, 트레이 메뉴, 알림,
  Android 무선 페어링 안내, 성능 표시까지 모두 한국어.
- **언어 자동 선택** — 설정 → 언어에 `자동 / Deutsch / English / 한국어` 추가.
  한국어판의 '자동'은 한국어 Windows는 한국어, 독일어 Windows는 독일어, 그 밖의 Windows도 한국어로 시작합니다
  (영어는 설정에서 직접 선택). `einstellungen.txt`에 `sprache=ko`로 저장됩니다.
- **설치 프로그램(Inno Setup) 한국어** — 설치 마법사와 마지막 안내 문구가 한국어로 표시됩니다.
- **한국어 글꼴** — 한국어 모드에서는 맑은 고딕(Malgun Gothic)을 우선 사용하고, 한국어 로케일(ko-kr)로 글자를 배치합니다.
- **GitHub Actions Windows 빌드** — `.github/workflows/build-windows.yml` 하나로 Windows 설치 파일(.exe)을
  Artifacts로 받을 수 있게 정리했습니다. (Linux 빌드/릴리스 초안 작업은 제외)
- **자동 업데이트 확인 비활성화** — 원본 저장소(eeemyn/SynqX)의 새 버전을 받아 설치하면 독일어/영어판으로
  덮어써지므로, 한국어판에서는 자동 업데이트 확인을 하지 않습니다(`crates/app/src/update.rs`의 `check()`).

## GitHub에 올려서 Windows 설치 파일(.exe) 받기

1. GitHub에서 새 저장소(Public 권장)를 만듭니다. (README 등 아무것도 추가하지 않고 빈 저장소로)
2. `SynqX_Korean_Source.zip`의 압축을 풉니다.
3. 저장소 화면 → **Add file → Upload files** 로 압축을 푼 폴더 **안의 내용물 전부**를 끌어다 놓고
   **Commit changes** 를 누릅니다.
   - `.github` 폴더가 반드시 포함되어야 합니다. (숨김 폴더가 안 보이면 Windows 탐색기에서 '숨긴 항목' 표시)
   - 파일이 100개 미만이라 웹 업로드로 충분합니다. 또는 GitHub Desktop / `git`으로 push해도 됩니다.
4. 저장소 상단 **Actions** 탭 → **Build Windows installer (Korean)** 워크플로가 자동으로 시작됩니다.
   시작되지 않았거나 다시 빌드하려면 워크플로를 고르고 **Run workflow** → **Run workflow** 를 누릅니다.
5. 5~7분 정도(캐시가 있으면 3~5분) 기다린 뒤, 실행 항목을 눌러 페이지 아래 **Artifacts** 에서
   `SynqX-Setup-1.7.1-Korean` 을 내려받습니다. (ZIP으로 받아지며 안에 `SynqX-Setup-1.7.1.exe`와 `.sha256`이 들어 있음)
6. 압축을 풀고 `SynqX-Setup-1.7.1.exe`를 실행해 설치합니다.
   - 서명되지 않은 앱이라 SmartScreen이 "알 수 없는 게시자"를 띄우면 **추가 정보 → 실행** 을 누릅니다.
   - 설치는 관리자 권한으로 진행되며, 방화벽에 SynqX AirPlay(개인 네트워크 전용) 규칙을 자동으로 등록합니다.
   - 설치 후 바탕 화면/시작 메뉴의 SynqX를 실행하면 바로 한국어 화면이 뜹니다.

### 주의할 점

- Actions에서 빌드가 실패하면 실행 화면에서 실패한 단계(주로 `Build installer (paket\paket-bauen.bat)`)의 로그를 확인하세요.
  네트워크 문제로 외부 다운로드(UxPlay, FFmpeg, Android platform-tools, scrcpy)가 실패한 경우 **Re-run failed jobs** 로 다시 시도하면 됩니다.
- 처음 빌드는 의존성 다운로드/컴파일 때문에 5~7분, 캐시가 있는 다음 빌드는 3~5분 정도 걸립니다.
- 빌드가 끝난 뒤 Artifacts는 14일 뒤 자동 삭제됩니다. 필요하면 미리 내려받아 두세요.
- iPhone과 PC는 같은 Wi-Fi(홈 네트워크)에 있어야 하고, Windows 네트워크 프로필은 '개인'이어야 합니다.
- 무료 GitHub 계정의 비공개(Private) 저장소에서도 Actions를 쓸 수 있지만, 공개(Public) 저장소는 무료 시간 제한이 없어 편합니다.

## 소스에서 직접 빌드하려면 (개발자용)

원본과 동일하게 MSYS2(UCRT64) + Rust가 필요합니다.

```bat
C:\msys64\usr\bin\bash.exe -lc "git clone https://github.com/FDH2/UxPlay ~/UxPlay && git -C ~/UxPlay checkout dcbeb072d537521037d9a3f99e9ce00cf0a93b71"
paket\paket-bauen.bat
```
