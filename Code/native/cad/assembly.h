/**
 * @file assembly.h
 * @brief 외부 STEP 파일을 공유 정의로 쓰는 XDE 작업 경계다.
 */
#pragma once

#include <filesystem>

/** @brief 선언한 인스턴스를 AP242로 내보내고 같은 커널에서 계층을 재수신한다. */
void assemble_step(const std::filesystem::path& request, const std::filesystem::path& output);
