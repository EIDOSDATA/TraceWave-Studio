/**
 * @file assembly.h
 * @brief 외부 STEP 파일을 공유 정의로 쓰는 XDE 작업 경계다.
 */
#pragma once

#include <filesystem>
#include <stdexcept>
#include <string>
#include <TopoDS_Shape.hxx>

struct StoredStep
{
    TopoDS_Shape shape;
    std::string unit;
    double to_mm;
};

class StoredStepError : public std::runtime_error
{
public:
    StoredStepError(const char* code, const char* message) : std::runtime_error(message), code(code)
    {
    }

    const char* code;
};

/** @brief 선언한 인스턴스를 AP242로 내보내고 같은 커널에서 계층을 재수신한다. */
void assemble_step(const std::filesystem::path& request, const std::filesystem::path& output);

/** @brief 봉인된 외부 STEP의 단일 고체를 읽고 확인한 길이 단위를 mm로 변환한다. */
StoredStep read_stored_solid(const std::filesystem::path& source);
