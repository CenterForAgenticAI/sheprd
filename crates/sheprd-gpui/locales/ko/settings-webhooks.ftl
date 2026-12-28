settings-webhooks-title = 웹훅 받기
settings-webhooks-description = GitHub이 릴레이를 거쳐 이 컴퓨터에 바뀐 점을 알려, 자동화를 시작하고 풀 리퀘스트를 새로 고칩니다.
settings-webhooks-note = GitHub이 첫 번째 릴레이를 거쳐 바뀐 점을 이 컴퓨터에 바로 알립니다. 그 릴레이의 운영자는 GitHub이 보내는 내용을 읽을 수 있습니다.
settings-webhooks-how = 작동 방식
settings-webhooks-how-title = 웹훅이 이 컴퓨터에 닿는 방식
settings-webhooks-how-github-name = GitHub
settings-webhooks-how-github = 웹훅마다 서명합니다
settings-webhooks-how-relay-name = Sheprd 릴레이
settings-webhooks-how-relay = 전달만 하고 보관하지 않습니다
settings-webhooks-how-computer-name = 이 컴퓨터
settings-webhooks-how-computer = GitHub이 서명하지 않은 것을 거부합니다
settings-webhooks-how-webhook = 웹훅
settings-webhooks-how-connection = QUIC 또는 WebSocket
settings-webhooks-how-reads = 릴레이가 읽을 수 있는 내용
settings-webhooks-how-reads-text = 연결한 저장소(비공개 저장소 포함)에 대해 GitHub이 보내는 내용: 풀 리퀘스트 내용, 댓글과 댓글이 인용한 코드, 커밋 메시지, 파일 이름, 검사 결과, 사람들의 이름과 이메일. 공개 릴레이는 Sheprd가 운영합니다.
settings-webhooks-how-never = 릴레이가 볼 수 없는 내용
settings-webhooks-how-never-text = 채팅, 터미널, GitHub 로그인 정보.
settings-webhooks-how-zone = 비공개로 유지하기
settings-webhooks-how-zone-text = 직접 릴레이를 운영하거나, 웹훅을 읽지 못한 채 전달하는 자체 웹 영역이 있는 릴레이를 사용하세요.
settings-webhooks-how-stop = 끄기
settings-webhooks-how-stop-text = 활동 막대의 웹훅에서 저장소도 하나씩 제거해야 GitHub이 릴레이로 보내는 것을 멈춥니다.
settings-webhooks-how-close = 완료
settings-webhooks-status = 상태
settings-webhooks-off = 꺼짐. Sheprd가 정해진 간격으로 GitHub을 확인합니다.
settings-webhooks-not-running = 원격 제어와 함께 시작합니다.
settings-webhooks-waiting = 릴레이를 기다리는 중…
settings-webhooks-no-zone = { $relay } 릴레이가 웹훅을 받지 않아서 GitHub이 이를 거쳐 이 컴퓨터에 닿을 수 없습니다. 릴레이 운영자가 켤 수 있습니다.
settings-webhooks-issuing = 인증서를 받는 중입니다. 1분쯤 걸릴 수 있습니다.
settings-webhooks-ready = { $count ->
    [0] 준비되었습니다. 아직 연결된 저장소가 없습니다.
   *[other] 준비되었습니다. 저장소 { $count }개가 연결되었습니다.
}
settings-webhooks-ready-only = 준비되었습니다.
settings-webhooks-ready-warning = 준비되었지만 경고가 있습니다: { $warning }
settings-webhooks-failed = 인증서를 받지 못했습니다: { $error }
settings-webhooks-show = 저장소 보기
