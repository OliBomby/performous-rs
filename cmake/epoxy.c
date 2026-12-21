// libepoxy exports mutable function pointer variables. Read the current
// entry for each call so Rust never aliases a loader slot as immutable
// and context switches keep libepoxy's normal dispatch.
#include <epoxy/gl.h>
#define PROC(name, type) PFNGL##type##PROC performous_gl##name(void) { return epoxy_gl##name; }
PROC(Finish, FINISH)
PROC(Clear, CLEAR)
PROC(BufferSubData, BUFFERSUBDATA)
PROC(ActiveTexture, ACTIVETEXTURE)
PROC(ClearColor, CLEARCOLOR)
PROC(Disable, DISABLE)
PROC(Enable, ENABLE)
PROC(Viewport, VIEWPORT)
PROC(ViewportArrayv, VIEWPORTARRAYV)
PROC(GenFramebuffers, GENFRAMEBUFFERS)
PROC(IsFramebuffer, ISFRAMEBUFFER)
PROC(DeleteFramebuffers, DELETEFRAMEBUFFERS)
PROC(BindFramebuffer, BINDFRAMEBUFFER)
PROC(FramebufferTexture2D, FRAMEBUFFERTEXTURE2D)
PROC(GetString, GETSTRING)
PROC(ReadPixels, READPIXELS)
