# Builds libmpv-2.dll with only what OddViewer uses: everything that plays, and nothing that makes videos, reads the web,
# or runs scripts. The result is LGPL-2.1 or later, and these are its exact sources.
#
#   docker build --output libs-new scripts/mpv
FROM mstorsjo/llvm-mingw:20261215 AS build
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends \
    git ca-certificates cmake ninja-build meson nasm pkg-config python3 python3-jinja2 python3-markupsafe gperf make \
    autoconf automake libtool xz-utils curl > /dev/null
ENV T=x86_64-w64-mingw32 P=/out PKG_CONFIG_LIBDIR=/out/lib/pkgconfig PKG_CONFIG_PATH= \
    CFLAGS="-O2 -ffunction-sections -fdata-sections" CXXFLAGS="-O2 -ffunction-sections -fdata-sections"
RUN mkdir -p $P/lib/pkgconfig && printf '%s\n' '[binaries]' "c='$T-clang'" "cpp='$T-clang++'" "ar='$T-ar'" "strip='$T-strip'" \
    "windres='$T-windres'" "dlltool='$T-dlltool'" "pkg-config='pkg-config'" "nasm='nasm'" \
    '[host_machine]' "system='windows'" "cpu_family='x86_64'" "cpu='x86_64'" "endian='little'" > /cross \
 && printf '%s\n' 'set -e' 'n=$1; shift' 'meson setup /b/$n /src/$n --cross-file /cross --prefix $P --libdir lib --buildtype release -Doptimization=2 -Ddefault_library=static -Db_ndebug=true --prefer-static --wrap-mode nodownload "$@"' 'ninja -C /b/$n install' > /m \
 && printf '%s\n' 'set -e' 'n=$1; shift' 'cmake -G Ninja -S /src/$n -B /b/$n -DCMAKE_SYSTEM_NAME=Windows -DCMAKE_SYSTEM_PROCESSOR=x86_64 -DCMAKE_C_COMPILER=$T-clang -DCMAKE_CXX_COMPILER=$T-clang++ -DCMAKE_RC_COMPILER=$T-windres -DCMAKE_FIND_ROOT_PATH=$P -DCMAKE_BUILD_TYPE=Release -DCMAKE_C_FLAGS_RELEASE="-DNDEBUG" -DCMAKE_CXX_FLAGS_RELEASE="-DNDEBUG" -DCMAKE_INSTALL_PREFIX=$P -DCMAKE_INSTALL_LIBDIR=lib -DBUILD_SHARED_LIBS=OFF -DCMAKE_POLICY_VERSION_MINIMUM=3.5 "$@"' 'ninja -C /b/$n install' > /c
WORKDIR /src
RUN printf '%s\n' 'set -e' 'git clone -q --depth 1 -b "$2" "$3" "$1"' > /get \
 && printf '%s\n' 'set -e' 'git init -q "$1"; cd "$1"; git fetch -q --depth 1 "$3" "$2"; git checkout -q FETCH_HEAD' > /at
RUN sh /get zlib v1.3.2 https://github.com/madler/zlib
RUN sh /get dav1d 1.6.0 https://github.com/videolan/dav1d
RUN sh /get freetype VER-2-15-0 https://github.com/freetype/freetype
RUN sh /get fribidi v1.0.18 https://github.com/fribidi/fribidi
RUN sh /get harfbuzz 15.2.0 https://github.com/harfbuzz/harfbuzz
RUN sh /get libass 0.17.5 https://github.com/libass/libass
RUN sh /get lcms2 lcms2.20 https://github.com/mm2/Little-CMS
RUN sh /get uchardet v0.0.8 https://gitlab.freedesktop.org/uchardet/uchardet
RUN sh /get spirv-cross vulkan-sdk-1.4.370.0 https://github.com/KhronosGroup/SPIRV-Cross
RUN sh /get shaderc v2026.5 https://github.com/google/shaderc && (cd shaderc && python3 utils/git-sync-deps > /dev/null 2>&1)
RUN sh /get iconv v0.0.11 https://github.com/win-iconv/win-iconv
RUN sh /get openmpt libopenmpt-0.8.11 https://github.com/OpenMPT/openmpt
RUN sh /get libplacebo v7.387.0 https://github.com/haasn/libplacebo && git -C libplacebo submodule update -q --init --depth 1
RUN sh /at ffmpeg d54a7f72202e186fa0e575fd24f6a083a4140938 https://github.com/FFmpeg/FFmpeg
RUN sh /at mpv 79b60256433fa170eef34523b9eab89fa81b2802 https://github.com/mpv-player/mpv
RUN cd zlib && make -s -f win32/Makefile.gcc PREFIX=$T- CC=$T-clang libz.a && install -D -t $P/lib libz.a && install -D -t $P/include zlib.h zconf.h \
 && printf 'Name: zlib\nDescription: z\nVersion: 1.3.2\nLibs: -L/out/lib -lz\nCflags: -I/out/include\n' > $P/lib/pkgconfig/zlib.pc
RUN sh /m dav1d -Denable_tools=false -Denable_tests=false && sh /m lcms2
RUN sh /m freetype -Dharfbuzz=disabled -Dpng=disabled -Dbrotli=disabled -Dbzip2=disabled -Dzlib=system \
 && sh /m fribidi -Ddocs=false -Dtests=false -Dbin=false \
 && sh /m harfbuzz -Dauto_features=disabled -Dfreetype=enabled -Dtests=disabled -Ddocs=disabled \
 && sh /m libass -Dfontconfig=disabled -Ddirectwrite=enabled -Dasm=enabled -Dlibunibreak=disabled
RUN sh /c uchardet -DBUILD_BINARY=OFF -DBUILD_STATIC=ON
# Turns old subtitles into Unicode, with the tables that Windows has.
RUN sh /c iconv -DBUILD_EXECUTABLE=OFF -DBUILD_TEST=OFF
# Songs from MOD, XM, IT, and S3M
RUN cd openmpt && sed -i "s/-fno-ipa-ra//g" Makefile build/make/*.mk && make -s -j$(nproc) CONFIG=mingw-w64 WINDOWS_ARCH=amd64 CC=$T-clang CXX=$T-clang++ LD=$T-clang++ AR=$T-ar \
    STATIC_LIB=1 SHARED_LIB=0 EXAMPLES=0 OPENMPT123=0 TEST=0 DEBUG=0 STRIP=0 bin/libopenmpt.a \
 && install -D -t $P/lib bin/libopenmpt.a && install -D -t $P/include/libopenmpt libopenmpt/libopenmpt*.h* \
 && printf 'Name: libopenmpt\nDescription: s\nVersion: 0.8.11\nLibs: -L/out/lib -lopenmpt -lc++ -lole32 -lrpcrt4\nCflags: -I/out/include\n' > $P/lib/pkgconfig/libopenmpt.pc
RUN sh /c spirv-cross -DSPIRV_CROSS_SHARED=OFF -DSPIRV_CROSS_CLI=OFF -DSPIRV_CROSS_ENABLE_TESTS=OFF \
 && printf 'Name: spirv-cross-c-shared\nDescription: s\nVersion: 0.68.0\nLibs: -L/out/lib -lspirv-cross-c -lspirv-cross-hlsl -lspirv-cross-msl -lspirv-cross-cpp -lspirv-cross-reflect -lspirv-cross-glsl -lspirv-cross-util -lspirv-cross-core -lc++\nCflags: -I/out/include/spirv_cross\n' > $P/lib/pkgconfig/spirv-cross-c-shared.pc
RUN sh /c shaderc -DSHADERC_SKIP_TESTS=ON -DSHADERC_SKIP_EXAMPLES=ON -DSHADERC_SKIP_COPYRIGHT_CHECK=ON -DSPIRV_SKIP_EXECUTABLES=ON -DENABLE_GLSLANG_BINARIES=OFF \
 && printf 'Name: shaderc\nDescription: s\nVersion: 2026.5\nLibs: -L/out/lib -lshaderc_combined -lc++\nCflags: -I/out/include\n' > $P/lib/pkgconfig/shaderc.pc
RUN sh /m libplacebo -Dvulkan=disabled -Dopengl=disabled -Dd3d11=enabled -Dshaderc=enabled -Dglslang=disabled -Dlcms=enabled \
    -Ddovi=enabled -Dlibdovi=disabled -Ddemos=false -Dtests=false
# All that reads and plays, and the two picture formats that a still of a video is saved in.
RUN mkdir -p /b/ffmpeg && cd /b/ffmpeg && /src/ffmpeg/configure --prefix=$P --arch=x86_64 --target-os=mingw32 --cross-prefix=$T- \
    --cc=$T-clang --cxx=$T-clang++ --enable-cross-compile --pkg-config=pkg-config --pkg-config-flags=--static \
    --disable-debug --disable-doc --disable-programs --disable-avdevice --disable-autodetect --disable-network \
    --enable-zlib --enable-iconv --enable-libopenmpt --enable-libdav1d --enable-d3d11va --enable-dxva2 --enable-w32threads \
    --disable-encoders --enable-encoder=png,mjpeg --disable-muxers --disable-protocols --enable-protocol=file,data,subfile,crypto \
    --disable-filters --enable-filter=aresample,aformat,anull,asetpts,atempo,volume,pan,loudnorm,dynaudnorm,format,null,scale,setpts,setsar,setdar,transpose,rotate,vflip,hflip,crop,pad,overlay,yadif,bwdif,hwdownload,hwupload,hwmap,fps \
    --extra-cflags="$CFLAGS -I$P/include" --extra-ldflags=-L$P/lib > /dev/null || { tail -30 ffbuild/config.log; exit 1; } ; make -s -j$(nproc) && make -s install
# Scales the small pictures over the line of a video.
RUN git clone -q --depth 1 -b release-3.0.6 --recurse-submodules --shallow-submodules https://github.com/sekrit-twc/zimg && cd zimg \
 && ./autogen.sh > /dev/null 2>&1 && ./configure --host=$T CC=$T-clang CXX=$T-clang++ CXXFLAGS="$CXXFLAGS -include exception" --prefix=$P --enable-static --disable-shared > /dev/null \
 && make -s -j$(nproc) install && sed -i 's/^Libs:.*/& -lc++/' $P/lib/pkgconfig/zimg.pc
# The build looks for this one only beside the libraries of the compiler.
RUN R=$(dirname $(dirname $(command -v $T-clang)))/$T && cp $P/include/iconv.h $R/include/ && cp $P/lib/libiconv.a $R/lib/
RUN cd /src/mpv && LDFLAGS="-static -Wl,--gc-sections -Wl,--icf=safe" sh /m mpv -Ddefault_library=shared -Dauto_features=disabled -Dgpl=false -Dcplayer=false -Dlibmpv=true \
    -Dlcms2=enabled -Dzimg=enabled -Dvector=enabled -Diconv=enabled -Dzlib=enabled -Duchardet=enabled -Dspirv-cross=enabled -Dshaderc=enabled -Dd3d11=enabled -Dd3d-hwaccel=enabled \
    -Dgl=disabled -Dwasapi=enabled -Dwin32-threads=enabled -Dwin32-smtc=disabled -Dlibavdevice=disabled \
 && $T-strip -o /libmpv-2.dll $P/bin/libmpv-2.dll && $T-objdump -p /libmpv-2.dll | grep "DLL Name" && ls -l /libmpv-2.dll
RUN cd /src && for f in dav1d/COPYING freetype/docs/FTL.TXT fribidi/COPYING harfbuzz/COPYING libass/COPYING lcms2/LICENSE uchardet/COPYING \
    iconv/readme.txt openmpt/LICENSE spirv-cross/LICENSE shaderc/LICENSE shaderc/third_party/glslang/LICENSE.txt \
    shaderc/third_party/spirv-tools/LICENSE libplacebo/LICENSE zimg/COPYING zlib/LICENSE; do \
    echo "==================== ${f%%/*} ($f)"; echo; cat "$f"; echo; done > /inside.txt
FROM scratch
COPY --from=build /libmpv-2.dll /inside.txt /
