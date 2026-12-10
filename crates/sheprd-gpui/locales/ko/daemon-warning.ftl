# 로컬 데몬 소켓이 앱의 검사를 통과하지 못했을 때의 알림입니다. "GUI"는 이 앱입니다. $command의 키(yes, no)는 그대로 둡니다.
daemon-warning-title = 로컬 Git과 PR 정보를 쓸 수 없음
daemon-warning-peer-user = 데몬의 사용자가 내 사용자인지 확인하지 못했습니다. 로컬 데몬을 내 사용자로 실행한 뒤 GUI를 다시 연결하세요.
daemon-warning-not-socket = 표준 로컬 엔드포인트가 없거나 소켓이 아닙니다. Git과 PR 정보를 켜려면 표준 로컬 세션에 연결하세요.
daemon-warning-other-socket = 표준 로컬 세션 소켓이 아닙니다. Git과 PR 정보를 켜려면 표준 로컬 세션에 연결하세요.
daemon-warning-socket-permissions =
    { $command ->
        [yes] 데몬 소켓의 소유자나 쓰기 권한을 믿을 수 없습니다. 소유자를 확인하고 그룹과 기타 사용자의 쓰기 권한을 없앤 뒤 GUI를 다시 연결하세요.
       *[no] 데몬 소켓의 소유자나 쓰기 권한을 믿을 수 없습니다. 내 사용자가 소유하게 하고 그룹과 기타 사용자의 쓰기 권한을 없앤 뒤 GUI를 다시 연결하세요.
    }
daemon-warning-directory-permissions =
    { $command ->
        [yes] 데몬 소켓 폴더는 내 사용자가 소유해야 하고, 모두가 쓸 수 있으면 안 됩니다. 소유자를 확인하고 모두 쓰기 권한을 없앤 뒤 GUI를 다시 연결하세요.
       *[no] 데몬 소켓 폴더는 내 사용자가 소유해야 하고, 모두가 쓸 수 있으면 안 됩니다. 내 사용자가 소유하게 하고 모두 쓰기 권한을 없앤 뒤 GUI를 다시 연결하세요.
    }
# macOS 전용. 로컬 Herdr 서버를 시작한 이 앱의 이전 실행이 종료되어, macOS가 이 앱의 개인정보 보호 권한을 패널의 프로그램에 적용하지 않습니다. $command의 키(yes, no)와 "Terminal > Reconnect"는 그대로 둡니다. yes이면 멈춤 명령이 다음 줄에 붙습니다.
daemon-warning-privacy-title = 패널에 개인정보 보호 권한이 없을 수 있음
daemon-warning-privacy-body =
    { $command ->
        [yes] 이 Herdr 서버는 이전에 실행된 Sheprd가 시작했기 때문에, macOS가 Sheprd에 허용한 파일 및 폴더나 로컬 네트워크 같은 권한을 패널의 프로그램에 주지 않고 묻지 않은 채 거부합니다. 고치려면 터미널에서 아래 명령을 실행한 뒤 Terminal > Reconnect를 선택하세요. 서버를 멈추면 패널에서 실행 중인 프로그램이 종료됩니다.
       *[no] 이 Herdr 서버는 이전에 실행된 Sheprd가 시작했기 때문에, macOS가 Sheprd에 허용한 파일 및 폴더나 로컬 네트워크 같은 권한을 패널의 프로그램에 주지 않고 묻지 않은 채 거부합니다. 고치려면 이 세션의 Herdr 서버를 멈춘 뒤 Terminal > Reconnect를 선택하세요. 서버를 멈추면 패널에서 실행 중인 프로그램이 종료됩니다.
    }
