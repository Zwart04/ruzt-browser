// Test-only observer. Count frames on the watch page, never ads or an embed.
function observeYoutube(report) {
    let video, frames = 0, start = 0, startFrames = 0, started = false;
    let playError;
    const timer = setInterval(() => {
        const next = document.querySelector('video.html5-main-video') ?? document.querySelector('video');
        if (next !== video) {
            video = next;
            frames = 0;
            started = false;
            playError = undefined;
            function frame(_, info) {
                if (next !== video) return;
                frames = info.presentedFrames;
                video.requestVideoFrameCallback(frame);
            }
            video?.requestVideoFrameCallback?.(frame);
        }
        if ((!video || video.readyState === 0) &&
            /sign in to confirm[^.!?]{0,50}not a bot/i.test(document.body?.innerText ?? '')) {
            clearInterval(timer);
            report({blocked: true});
            return;
        }
        if (!video || document.querySelector('.ad-showing')) {
            started = false;
            report({title: document.title, playerError: document.querySelector('.ytp-error-content-wrap')?.innerText});
            return;
        }
        if (!video.muted) video.muted = true;
        if (video.paused && video.readyState >= 1 && !started && !playError) {
            video.play().catch(error => { playError = error.name; });
        }
        const time = video.currentTime;
        if (!started || time < start) {
            start = time;
            startFrames = frames;
            started = frames > 0;
        }
        const passed = time - start >= 1 && frames > startFrames;
        report({passed, time, frames, paused: video.paused, ready: video.readyState, error: video.error?.code, playError});
        if (passed) clearInterval(timer);
    }, 250);
}
