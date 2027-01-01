# 기기 추가 대화상자: 틀과 레일, SSH 호스트 양식입니다. 클라우드 제공자와 WSL은 원래 이름을 씁니다.
add-device-title = 기기 추가
add-device-close = 닫기
add-device-source-host = SSH 호스트
add-device-source-nearby = 근처의 Sheprd
add-device-source-catalog = 제공자 추가
add-device-cloud-heading = 클라우드
add-device-offer-ssh-wsl-cloud = SSH 호스트, WSL 배포판, 클라우드 머신
add-device-offer-ssh-wsl = SSH 호스트나 WSL 배포판
add-device-offer-ssh-cloud = SSH 호스트나 클라우드 머신
add-device-offer-ssh = SSH로 원격 호스트 설정
add-device-coder-connect = 설정에서 Coder 배포를 연결한 뒤, 여기에서 워크스페이스를 만들거나 붙이세요.
add-device-open-settings = 설정 열기…
add-device-providers-all-set = 모든 클라우드 제공자가 설정되어 SSH 옆에 보입니다.
add-device-providers-lead = 설정에서 제공자를 설정하면 기기 추가가 SSH 옆에 보여 줍니다.
# $target은 user@host나 SSH 별칭처럼 사용자가 입력한 값이고, $user는 SSH가 정한 로그인입니다.
add-device-target-placeholder = user@hostname 또는 SSH 별칭
add-device-label-placeholder = SSH 대상
add-device-intro = Sheprd가 SSH로 호스트를 확인하고 기기를 저장합니다. 설치와 SSH 입력 요청을 포함한 준비는 이 대화 상자에서 진행합니다. 설치하면 원격 셸의 PATH에 ~/.local/bin을 추가합니다.
add-device-target = SSH 대상
add-device-label = 라벨(선택 사항)
add-device-session = 원격 세션(선택 사항)
add-device-checking = { $target } 확인 중…
add-device-starting = { $target }에 Herdr가 설치되어 있지만 실행 중이 아닙니다. 시작하는 중…
add-device-saving = { $target }에서 Herdr가 실행 중입니다. 기기를 저장하는 중…
add-device-fetching-key = { $target }의 호스트 키를 가져오는 중…
add-device-verifying = { $target }이(가) 아직 저장되지 않았는지 확인하는 중…

add-device-cancel = 취소
add-device-trust-key = 키 신뢰
add-device-submit = 기기 추가
add-device-submit-checking = 확인하는 중…
add-device-check-failed = { $target } 확인: { $error }
add-device-ssh-failed = { $target }(으)로 SSH: { $error }

add-device-local-network-settings = 로컬 네트워크 설정 열기
add-device-local-network-waiting = macOS가 로컬 네트워크에서 Sheprd의 { $target } 연결을 거부했습니다. macOS가 물으면 Sheprd를 허용하거나, 시스템 설정 › 개인정보 보호 및 보안 › 로컬 네트워크에서 켜세요. Sheprd가 스스로 다시 확인합니다.
# $known_hosts는 키를 저장하는 파일이고, $host_file은 호스트에 있는 키 파일입니다.
add-device-key-changed = { $target }의 호스트 키가 전에 신뢰한 키와 다릅니다. 누군가 연결을 가로채고 있을 수 있으니 터미널에서 확인하세요.
add-device-key-fetch-failed = { $target }의 호스트 키 가져오기: { $error }
add-device-key-unknown = { $target }은(는) 아직 알려진 호스트가 아닙니다. 이 지문이 호스트의 키와 같을 때만 신뢰하세요:
add-device-key-check = 호스트에서 ssh-keygen -lf { $host_file }을(를) 실행하면 지문이 나옵니다. 신뢰하면 키를 { $known_hosts }에 추가합니다.
add-device-ask-install = { $target }에서 herdr-core를 찾을 수 없습니다. 설치할까요?
add-device-ask-update = { $target }의 Herdr 버전이 이 앱과 호환되지 않습니다. herdr-core를 설치할까요?
add-device-ask-terminal = { $target }을(를) 준비하려면 SSH 암호나 호스트 키 같은 입력이 필요합니다. 여기에서 이어 갈까요?
add-device-ask-restart = { $target }의 Herdr 서버를 다시 시작할까요? 실행 중인 패인을 멈추기 전에 준비 과정이 여기에서 확인을 묻습니다.
# $example은 name@host처럼 로그인 자리에 예시 이름을 넣은 대상입니다.
add-device-ask-key-user = { $target }에서 { $user } 계정으로 사용할 수 있는 SSH 키를 찾지 못했습니다. 다른 계정으로 로그인한다면 대상을 { $example }로 바꾸고 Enter를 눌러 확인하세요. { $user } 계정을 쓰려면 SSH 키를 설치할까요? 여기에서 암호를 입력하면 키를 설치한 뒤 호스트를 다시 확인합니다.
add-device-ask-key = { $target }에서 SSH 키를 하나도 받아들이지 않았습니다. 키를 설치할까요? 여기에서 암호를 입력하면 키를 설치한 뒤 호스트를 다시 확인합니다.
add-device-example-user = name
add-device-install = herdr-core 설치

add-device-open-terminal = 준비 계속
add-device-set-up-key = 키 로그인 설정

add-device-terminal-input = { $target }을(를) 준비하려면 터미널이 필요합니다. SSH가 암호나 호스트 키 같은 입력을 요구합니다. 터미널에서 `herdr machine add { $target }`을(를) 실행한 뒤 기기를 다시 추가하세요.
add-device-terminal-restart = { $target }을(를) 준비하려면 터미널이 필요합니다. 그곳의 Herdr 서버를 다시 시작해야 합니다. 터미널에서 `herdr machine add { $target }`을(를) 실행한 뒤 기기를 다시 추가하세요.
add-device-terminal-key-user = { $target }을(를) 준비하려면 터미널이 필요합니다. 사용자 { $user }의 SSH 키를 하나도 받지 않았습니다(다른 사용자로 로그인하려면 { $example }을(를) 쓰세요). 터미널에서 `herdr machine add { $target }`을(를) 실행한 뒤 기기를 다시 추가하세요.
add-device-terminal-key = { $target }을(를) 준비하려면 터미널이 필요합니다. SSH 키를 하나도 받지 않았습니다. 터미널에서 `herdr machine add { $target }`을(를) 실행한 뒤 기기를 다시 추가하세요.
add-device-skip-host-key = 호스트 키 확인 건너뛰기(위험)
add-device-skip-host-key-warning = Herdr가 이 호스트가 내미는 어떤 키든 지금과 앞으로의 모든 연결에서 받습니다. 연결을 가로챌 수 있는 사람은 누구나 호스트인 척하고 터미널을 읽을 수 있습니다. Coder 워크스페이스처럼 키를 유지하지 않는 호스트에만 쓰세요.
add-device-share = 내 다른 컴퓨터에서도 연결하도록 허용
add-device-share-detail = 컴퓨터마다 SSH를 설정하지 않아도 릴레이를 통해 연결됩니다. 이 컴퓨터는 계속 자체 SSH를 사용합니다.
add-device-share-more = 작동 방식과 안전성
add-device-share-less = 세부 정보 숨기기
add-device-share-what = 하는 일
add-device-share-what-detail = 플릿의 모든 컴퓨터가 어떤 네트워크에서든 이 호스트의 터미널을 열 수 있습니다.
add-device-share-adds = 호스트에 추가되는 것
add-device-share-adds-detail = 서버에는 관리자 권한 없이 내 계정에 작은 프로그램인 sheprd-relay-agent가 설치됩니다. 릴레이로 나가는 연결만 사용하므로 포트를 열지 않습니다. Sheprd가 실행 중인 컴퓨터는 대신 플릿에 참여하며, 그러면 서로의 터미널을 열 수 있습니다.
add-device-share-private = 릴레이가 볼 수 있는 것
add-device-share-private-detail = 네트워크 주소, 공개 키, 시간, 크기입니다. 연결은 종단 간 암호화되므로 터미널이나 파일은 읽을 수 없습니다.
add-device-share-access = 접근할 수 있는 대상
add-device-share-access-detail = 각자의 키를 가진 플릿의 컴퓨터만 가능합니다. 그중 어느 컴퓨터든 여기서 터미널을 열 수 있으므로, 컴퓨터를 잃어버리면 설정 > 플릿에서 제거하세요. 호스트는 제거 사실을 전달받으면 접근을 차단합니다.
add-device-share-no-fleet = 이 컴퓨터는 아직 플릿에 없으므로 공유할 다른 컴퓨터가 없습니다. 나중에 설정 > 플릿에서 이 호스트를 공유할 수 있습니다.
add-device-share-settings = 플릿 설정 열기
add-device-add-to-fleet-unchecked = 확인하지 않은 SSH 호스트는 플릿에 추가할 수 없습니다.
add-device-installing-core = { $target }에 herdr-core 설치 중…
add-device-tailscale-refused = Tailscale SSH에서 본인 확인을 요청했습니다. 주소를 열어 인증한 뒤 호스트를 다시 확인하세요.
