settings-webhooks-title = 웹훅 받기
settings-webhooks-description = GitHub이 릴레이를 거쳐 이 컴퓨터에 바뀐 점을 알려, 자동화를 시작하고 풀 리퀘스트를 새로 고칩니다.
settings-webhooks-note = GitHub이 릴레이를 거쳐 이 컴퓨터에 닿을 수 있습니다. 릴레이는 GitHub이 보내는 내용을 읽지 않고 전달합니다.
settings-webhooks-off = 꺼짐. Sheprd가 정해진 간격으로 GitHub을 확인합니다.
settings-webhooks-not-running = 원격 제어와 함께 시작합니다.
settings-webhooks-waiting = 릴레이를 기다리는 중…
settings-webhooks-no-zone = { $relay } 릴레이에 웹 영역이 없어서 GitHub이 이를 거쳐 이 컴퓨터에 닿을 수 없습니다.
settings-webhooks-issuing = 인증서를 받는 중입니다. 1분쯤 걸릴 수 있습니다.
settings-webhooks-ready = { $count ->
    [0] 준비되었습니다. 아직 연결된 저장소가 없습니다.
   *[other] 준비되었습니다. 저장소 { $count }개가 연결되었습니다.
}
settings-webhooks-ready-only = 준비되었습니다.
settings-webhooks-ready-warning = 준비되었지만 경고가 있습니다: { $warning }
settings-webhooks-failed = 인증서를 받지 못했습니다: { $error }
settings-webhooks-show = 저장소 보기
